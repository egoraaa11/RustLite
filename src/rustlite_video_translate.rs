// SPDX-License-Identifier: MPL-2.0
//! User-initiated subtitle translation for HTML5 video. No audio capture or automatic cloud calls.
#[path = "rustlite_video_cues.rs"]
mod cues;
use cues::{Cue, batch, parse_file};
use serde_json::{Value, json};
use servo::{JSValue, WebView, WebViewId};
use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

const CAPTURE: &str = r#"(() => {
    const videos = Array.from(document.querySelectorAll('video'));
    let index = videos.findIndex(v => !v.paused && v.readyState >= 1);
    if (index < 0) index = videos.findIndex(v => v.readyState >= 1);
    if (index < 0) return '';
    const v = videos[index], at = v.currentTime;
    const tracks = Array.from(v.textTracks || []).filter(t => t.kind === 'subtitles' || t.kind === 'captions');
    const track = tracks.find(t => t.mode === 'showing' && t.cues && t.cues.length)
        || tracks.find(t => t.cues && t.cues.length);
    let cues = [], count = 0;
    if (track) for (let i=0; i<Math.min(track.cues.length,20000); i++) {
        const c = track.cues[i];
        if (c.endTime <= at || typeof c.text !== 'string') continue;
        const text = c.text.slice(0,1500);
        if (!text.trim()) continue;
        count += text.length;
        if (count > 8000 || cues.length >= 100) break;
        cues.push({start:c.startTime,end:c.endTime,text});
    }
    return JSON.stringify({index, source:v.currentSrc, at, cues});
})()"#;

const REMOVE: &str = r#"(() => {
    if (typeof window.__rustliteStopVideoTranslation === 'function')
        window.__rustliteStopVideoTranslation();
})()"#;

const OVERLAY: &str = r#"(() => {
    const data = __RUSTLITE_DATA__;
    const v = document.querySelectorAll('video')[data.index];
    if (!v || v.currentSrc !== data.source || !document.body) return false;
    if (typeof window.__rustliteStopVideoTranslation === 'function') window.__rustliteStopVideoTranslation();
    const box = document.createElement('div');
    box.setAttribute('aria-live','off');
    Object.assign(box.style,{position:'fixed',zIndex:'2147483647',pointerEvents:'none',
      display:'none',padding:'8px 14px',borderRadius:'7px',background:'rgba(12,14,18,.88)',
      color:'white',font:'600 18px Segoe UI, sans-serif',textAlign:'center',
      whiteSpace:'pre-line',overflowWrap:'anywhere',boxSizing:'border-box'});
    document.body.appendChild(box);
    const events = ['timeupdate','seeking','seeked','pause','play','loadedmetadata','ended'];
    function paint() {
        if (!v.isConnected || v.currentSrc !== data.source) { stop(); return; }
        const t = v.currentTime;
        const line = data.cues.filter(c => c.start <= t && t < c.end).map(c=>c.text).join('\n');
        const r = v.getBoundingClientRect();
        if (!line || r.width < 40 || r.height < 40 || r.bottom < 0 || r.top > innerHeight) {
            box.style.display='none'; return;
        }
        if (box.textContent !== line) box.textContent = line;
        box.style.left = Math.max(0,r.left + r.width*.07) + 'px';
        box.style.width = Math.min(r.width*.86,innerWidth) + 'px';
        box.style.top = Math.min(innerHeight-24,r.bottom-Math.min(60,r.height*.18))+'px';
        box.style.transform='translateY(-100%)';
        box.style.display='block';
    }
    function stop() {
        events.forEach(e=>v.removeEventListener(e,paint));
        v.removeEventListener('emptied',stop);
        window.removeEventListener('resize',paint);
        window.removeEventListener('scroll',paint,true);
        box.remove();
        if (window.__rustliteStopVideoTranslation===stop) delete window.__rustliteStopVideoTranslation;
    }
    events.forEach(e=>v.addEventListener(e,paint));
    v.addEventListener('emptied',stop);
    window.addEventListener('resize',paint);
    window.addEventListener('scroll',paint,true);
    window.__rustliteStopVideoTranslation=stop;
    paint(); return true;
})()"#;

struct Video {
    id: WebViewId,
    page: String,
    index: u64,
    source: String,
    at: f64,
    cues: Vec<Cue>,
}
impl Video {
    fn matches(&self, view: &WebView) -> bool {
        view.id() == self.id && view.url().is_some_and(|url| url.as_str() == self.page)
    }
    fn from_json(id: WebViewId, page: String, raw: &str) -> Option<Self> {
        if raw.len() > 100_000 { return None; }
        let v: Value = serde_json::from_str(raw).ok()?;
        let source = v["source"].as_str()?.to_owned();
        if source.is_empty() || source.len() > 8192 { return None; }
        let at = v["at"].as_f64()?;
        if !at.is_finite() || at < 0.0 { return None; }
        let entries = v["cues"].as_array()?;
        if entries.len() > cues::MAX_CUES { return None; }
        let list = entries.iter().filter_map(|c| Some(Cue {
            start: c["start"].as_f64()?, end: c["end"].as_f64()?, text:c["text"].as_str()?.to_owned(),
        })).collect();
        Some(Self {id, page, index:v["index"].as_u64()?,source,at,cues:batch(list,at)})
    }
    fn data(&self, translated: &[Cue]) -> Value {
        json!({"index":self.index,"source":self.source,
            "cues":translated.iter().map(|c|json!({"start":c.start,"end":c.end,"text":c.text})).collect::<Vec<_>>()})
    }
}

#[derive(Default)]
struct State {
    video: Option<Video>,
    translated: Vec<Cue>,
    status: String,
    loading: bool,
    api_key: String,
    folder: String,
    consent: bool,
    job: Option<Receiver<Result<Vec<Cue>, &'static str>>>,
    overlay: Option<WebView>,
    voice: Option<voice::Voice>,
    last_cue: Option<usize>,
    last_poll: Option<Instant>,
    clock_pending: bool,
}
thread_local! { static STATE: RefCell<State> = RefCell::new(State::default()); }

fn clear_secret(secret: &mut String) {
    // Best-effort clearing of the owned buffer, not a guarantee about all GUI copies.
    unsafe { for byte in secret.as_bytes_mut() { std::ptr::write_volatile(byte, 0); } }
    secret.clear();
}

#[cfg(windows)]
fn translate(cues: Vec<Cue>, mut key: String, folder: String) -> Result<Vec<Cue>, &'static str> {
    use std::{io::Write, path::PathBuf, process::{Command, Stdio}};
    use std::os::windows::process::CommandExt;
    const SCRIPT: &str = r#"
$ErrorActionPreference='Stop'
[Console]::InputEncoding=[Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
try {
 $request=ConvertFrom-Json ([Console]::In.ReadToEnd())
 $body=@{folderId=$request.folder;targetLanguageCode='ru';format='PLAIN_TEXT';texts=@($request.texts)}
 $result=Invoke-RestMethod -Method Post -Uri 'https://translate.api.cloud.yandex.net/translate/v2/translate' -Headers @{Authorization=('Api-Key '+$request.key)} -ContentType 'application/json; charset=utf-8' -Body ([Text.Encoding]::UTF8.GetBytes(($body|ConvertTo-Json -Compress -Depth 5))) -TimeoutSec 30 -MaximumRedirection 0
 $texts=@($result.translations | ForEach-Object {[string]$_.text})
 [Console]::Out.Write((ConvertTo-Json -InputObject $texts -Compress))
} catch { exit 1 }
"#;
    let Some(root)=std::env::var_os("SystemRoot") else {clear_secret(&mut key);return Err("Нет Windows PowerShell.");};
    let exe=PathBuf::from(root).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let mut child=match Command::new(exe).args(["-NoLogo","-NoProfile","-NonInteractive","-Command",SCRIPT])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x08000000).spawn() {
        Ok(child)=>child,Err(_)=>{clear_secret(&mut key);return Err("Не удалось запустить переводчик.");}
    };
    let mut payload=format!("{{\"key\":{},\"folder\":{},\"texts\":{}}}",
        serde_json::to_string(&key).map_err(|_|"Ошибка ключа.")?,
        serde_json::to_string(&folder).map_err(|_|"Ошибка каталога.")?,
        serde_json::to_string(&cues.iter().map(|c|&c.text).collect::<Vec<_>>()).map_err(|_|"Ошибка текста.")?);
    clear_secret(&mut key);
    let written=child.stdin.take().is_some_and(|mut input|input.write_all(payload.as_bytes()).is_ok());
    clear_secret(&mut payload);
    if !written {let _=child.kill();let _=child.wait();return Err("Ошибка передачи запроса.");}
    let output=child.wait_with_output().map_err(|_|"Ошибка процесса перевода.")?;
    if !output.status.success() || output.stdout.len()>150_000 {return Err("Перевод не получен. Проверьте ключ, каталог, сеть и баланс Yandex Cloud.");}
    let texts: Vec<String>=serde_json::from_slice(&output.stdout).map_err(|_|"Некорректный ответ перевода.")?;
    if texts.len()!=cues.len() || texts.iter().any(|t|t.trim().is_empty()||t.chars().count()>5000) {return Err("Неполный ответ перевода.");}
    Ok(cues.into_iter().zip(texts).map(|(c,text)|Cue{start:c.start,end:c.end,text}).collect())
}
#[cfg(not(windows))]
fn translate(_:Vec<Cue>,mut key:String,_:String)->Result<Vec<Cue>,&'static str>{
    clear_secret(&mut key);Err("Перевод поддерживается в Windows.")
}

// One optional voice process for a video, never a permanent background service.
// Only translated cue text is sent over its private stdin pipe.
#[cfg(windows)]
mod voice {
    use std::{io::Write,path::PathBuf,process::{Child,Command,Stdio},sync::mpsc::{self,SyncSender}};
    use std::os::windows::process::CommandExt;
    pub(super) struct Voice{ child:Child, tx:SyncSender<String> }
    impl Voice {
        pub(super) fn start()->Option<Self>{
            const SCRIPT:&str=r#"
$ErrorActionPreference='Stop'
[Console]::InputEncoding=[Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName System.Speech
$s=[System.Speech.Synthesis.SpeechSynthesizer]::new()
try {
 $v=$s.GetInstalledVoices()|Where-Object {$_.Enabled -and $_.VoiceInfo.Culture.TwoLetterISOLanguageName -eq 'ru'}|Select-Object -First 1
 if (!$v) {exit 2}
 $s.SelectVoice($v.VoiceInfo.Name)
 while ($null -ne ($line=[Console]::In.ReadLine())) {
  $s.SpeakAsyncCancelAll()
  $text=ConvertFrom-Json $line
  if ($text) { $null=$s.SpeakAsync([string]$text) }
 }
} finally {$s.Dispose()}
"#;
            let exe=PathBuf::from(std::env::var_os("SystemRoot")?).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
            let mut child=Command::new(exe).args(["-NoLogo","-NoProfile","-NonInteractive","-Command",SCRIPT])
                .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x08000000).spawn().ok()?;
            let Some(mut input)=child.stdin.take() else {let _=child.kill();let _=child.wait();return None;};
            let (tx,rx)=mpsc::sync_channel::<String>(4);
            if std::thread::Builder::new().name("rustlite-video-voice".into()).spawn(move||{
                while let Ok(text)=rx.recv(){
                    let Ok(line)=serde_json::to_string(&text) else {continue;};
                    if writeln!(input,"{line}").is_err()||input.flush().is_err(){break;}
                }
            }).is_err(){let _=child.kill();let _=child.wait();return None;}
            Some(Self{child,tx})
        }
        pub(super) fn send(&mut self,text:&str){let _=self.tx.try_send(text.to_owned());}
        pub(super) fn alive(&mut self)->bool{matches!(self.child.try_wait(),Ok(None))}
    }
    impl Drop for Voice{
        fn drop(&mut self){let _=self.child.kill();let _=self.child.wait();}
    }
}
#[cfg(not(windows))]
mod voice {
    pub(super) struct Voice;
    impl Voice {
        pub(super) fn start()->Option<Self>{None}
        pub(super) fn send(&mut self,_:&str){}
        pub(super) fn alive(&mut self)->bool{false}
    }
}
fn stop_overlay(s:&mut State){
    if let Some(view)=s.overlay.take(){view.evaluate_javascript(REMOVE, |_|{});}
    s.voice=None;s.last_cue=None;s.clock_pending=false;s.last_poll=None;
}
fn capture(view:&WebView,ctx:&egui::Context){
    let Some(page)=view.url().filter(|u|matches!(u.scheme(),"http"|"https"|"file")) else{return;};
    let id=view.id();let page=page.to_string();let ctx=ctx.clone();
    STATE.with(|cell|{let mut s=cell.borrow_mut();stop_overlay(&mut s);s.video=None;s.translated.clear();s.loading=true;s.consent=false;s.status="Ищем видео и субтитры…".into();});
    view.evaluate_javascript(CAPTURE,move|result|{
        STATE.with(|cell|{
            let mut s=cell.borrow_mut();s.loading=false;
            s.video=match result{Ok(JSValue::String(raw))=>Video::from_json(id,page,&raw),_=>None};
            s.status=match &s.video {
                Some(v) if v.cues.is_empty()=>"Видео найдено. Включите субтитры на сайте и повторите поиск либо выберите SRT/VTT.".into(),
                Some(v)=>format!("Найдено реплик: {}. Проверьте текст перед отправкой.",v.cues.len()),
                None=>"HTML5-видео не найдено или ещё не загружено.".into(),
            };
        });
        ctx.request_repaint();
    });
}

pub(crate) fn menu(ui:&mut egui::Ui,view:Option<&WebView>){
    ui.label("Перевод видео на русский");
    ui.small("Перевод доступных субтитров с синхронизацией по времени. Речь без субтитров не распознаётся.");
    ui.small("Yandex Cloud Translate: нужен свой API-ключ и ID каталога. Возможна платная тарификация. Передаются только выбранные реплики.");
    let mut request_capture=false;
    STATE.with(|cell|{
        let mut s=cell.borrow_mut();
        let same=s.video.as_ref().zip(view).is_some_and(|(v,w)|v.matches(w));
        let busy=s.loading||s.job.is_some();
        if ui.add_enabled(!busy&&view.is_some(),egui::Button::new("Найти видео и субтитры")).clicked(){request_capture=true;}
        if ui.add_enabled(same&&!busy,egui::Button::new("Загрузить свой SRT / VTT")).clicked(){
            if let Some(path)=rfd::FileDialog::new().add_filter("Субтитры",&["srt","vtt"]).pick_file(){
                use std::io::Read;
                let data=std::fs::File::open(path).and_then(|f|{
                    let mut data=String::new();f.take(2*1024*1024+1).read_to_string(&mut data)?;Ok(data)
                });
                match data{
                    Ok(data) if data.len()<=2*1024*1024=>{
                        stop_overlay(&mut s);
                        s.translated.clear();s.consent=false;
                        if let Some(v)=s.video.as_mut(){v.cues=parse_file(&data,v.at);s.status=format!("Реплик из файла: {}",v.cues.len());}
                    },
                    _=>s.status="Нужен UTF-8 файл до 2 МБ.".into(),
                }
            }
        }
        if same && s.video.as_ref().is_some_and(|v|!v.cues.is_empty()) && !busy {
            ui.label("ID каталога Yandex Cloud");
            ui.add(egui::TextEdit::singleline(&mut s.folder).char_limit(50));
            ui.label("API-ключ (только на текущий запрос)");
            ui.add(egui::TextEdit::singleline(&mut s.api_key).password(true).char_limit(256));
            if let Some(v)=&s.video {
                egui::ScrollArea::vertical().id_salt("rustlite-video-preview").max_height(145.0).show(ui,|ui|{
                    for c in &v.cues {ui.label(&c.text);}
                });
            }
            ui.checkbox(&mut s.consent,"Разрешаю отправить показанные субтитры в Yandex Cloud");
            let valid=s.consent&&!s.api_key.trim().is_empty()&&!s.folder.trim().is_empty()
                &&s.api_key.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))
                &&s.folder.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b));
            if ui.add_enabled(valid,egui::Button::new("Перевести и показать")).clicked(){
                let source=s.video.as_ref().unwrap().cues.clone();
                let key=std::mem::take(&mut s.api_key);let folder=s.folder.clone();
                s.consent=false;let (tx,rx)=mpsc::channel();let ctx=ui.ctx().clone();
                match std::thread::Builder::new().name("rustlite-video-translate".into()).spawn(move||{
                    let _=tx.send(translate(source,key,folder));ctx.request_repaint();
                }){
                    Ok(_)=>{s.job=Some(rx);s.status="Переводим субтитры…".into();},
                    Err(_)=>s.status="Не удалось запустить перевод.".into(),
                }
            }
        }
        if busy{ui.spinner();}
        if s.overlay.is_some(){
            ui.small("Озвучка: нужен установленный русский голос Windows. Это чтение реплик, не нейродубляж.");
            let mut enabled=s.voice.is_some();
            if ui.checkbox(&mut enabled,"Озвучивать перевод").changed(){
                s.voice=if enabled{voice::Voice::start()}else{None};
                s.last_cue=None;s.last_poll=None;
                if enabled&&s.voice.is_none(){s.status="Не удалось запустить голос Windows.".into();}
            }
            if ui.button("Отключить перевод").clicked(){stop_overlay(&mut s);s.status="Перевод отключён.".into();}
        }
        ui.small("Поддержка встроенных дорожек зависит от сайта. Перевод ограничен ближайшими 100 репликами / 8000 символами; для продолжения повторите поиск.");
        if !s.status.is_empty(){ui.label(&s.status);}
    });
    if request_capture {if let Some(view)=view{capture(view,ui.ctx());}}
}

pub(crate) fn tick(ctx:&egui::Context,active:Option<&WebView>){
    let mut install=None;let mut clock=None;
    STATE.with(|cell|{
        let mut s=cell.borrow_mut();
        let same=s.video.as_ref().zip(active).is_some_and(|(v,w)|v.matches(w));
        if !same && s.overlay.is_some(){stop_overlay(&mut s);}
        if let Some(result)=s.job.as_ref().map(|rx|rx.try_recv()){
            match result{
                Ok(Ok(translated))=>{
                    s.job=None;
                    if same {
                        stop_overlay(&mut s);
                        if let Some(v)=&s.video {
                            let script=OVERLAY.replace("__RUSTLITE_DATA__",&v.data(&translated).to_string());
                            install=active.map(|w|(w.clone(),script));
                        }
                        s.translated=translated;
                        s.status="Перевод получен. Подключаем субтитры…".into();
                    } else {s.status="Вкладка изменилась. Результат не внедрён.".into();}
                },
                Ok(Err(e))=>{s.job=None;s.status=e.into();},
                Err(TryRecvError::Disconnected)=>{s.job=None;s.status="Запрос прерван.".into();},
                Err(TryRecvError::Empty)=>{},
            }
        }
        if s.voice.as_mut().is_some_and(|v|!v.alive()){
            s.voice=None;s.status="Русский голос Windows недоступен или озвучка остановлена.".into();
        }
        if same && s.voice.is_some() && s.overlay.is_some(){
            ctx.request_repaint_after(Duration::from_millis(250));
            if !s.clock_pending && s.last_poll.is_none_or(|t|t.elapsed()>=Duration::from_millis(250)){
                if let Some(v)=&s.video{
                    let data=json!({"index":v.index,"source":v.source});
                    let script=format!(r#"(() => {{const d={data},v=document.querySelectorAll('video')[d.index];if(!v||v.currentSrc!==d.source||typeof window.__rustliteStopVideoTranslation!=='function')return -2;return v.paused||v.seeking||v.ended?-1:v.currentTime;}})()"#);
                    clock=active.map(|w|(w.clone(),script));s.clock_pending=true;s.last_poll=Some(Instant::now());
                }
            }
        }
    });
    if let Some((view,script))=install{
        let ctx=ctx.clone();let installed=view.clone();
        view.evaluate_javascript(script,move|result|{
            STATE.with(|cell|{
                let mut s=cell.borrow_mut();
                if s.video.as_ref().is_some_and(|v|v.matches(&installed)) && matches!(result,Ok(JSValue::Boolean(true))){
                    s.overlay=Some(installed);s.status="Русские субтитры подключены.".into();
                }else{s.status="Не удалось подключить субтитры к видео.".into();}
            });ctx.request_repaint();
        });
    }
    if let Some((view,script))=clock{
        let ctx=ctx.clone();let id=view.id();
        view.evaluate_javascript(script,move|result|{
            STATE.with(|cell|{
                let mut s=cell.borrow_mut();s.clock_pending=false;
                if s.video.as_ref().is_none_or(|v|v.id!=id)||s.voice.is_none(){return;}
                let time=match result{Ok(JSValue::Number(t))=>t,_=>-2.0};
                if time == -2.0{stop_overlay(&mut s);return;}
                let cue=if time>=0.0 {s.translated.iter().position(|c|c.start<=time&&time<c.end)}else{None};
                if cue!=s.last_cue{
                    let text=cue.map(|i|s.translated[i].text.clone()).unwrap_or_default();
                    if let Some(voice)=s.voice.as_mut(){voice.send(&text);}
                    s.last_cue=cue;
                }
            });ctx.request_repaint();
        });
    }
}
