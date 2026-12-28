//! Single-file import control, independent of the project lock held by lite_read.
//! No PIDs, file paths or OCR text cross the control channel.
use super::{store::ReadResult, Library};
use crate::{
    engine::{err, Pages, Progress, Res, Stage},
    Doc,
};
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Mutex, MutexGuard},
};

pub(crate) struct Picked {
    pub path: PathBuf,
    pub subdir: PathBuf,
    pub scan: bool,
}

#[derive(PartialEq, Eq)]
pub(crate) struct Key {
    pub session: String,
    pub month: String,
    pub token: String,
}

#[derive(PartialEq, Eq)]
enum Phase {
    Reading,
    Cancelled,
    Saving,
}

struct Current {
    key: Key,
    phase: Phase,
    child: Option<Child>,
}

#[derive(Default)]
pub(crate) struct Imports(Mutex<Option<Current>>);

const SKIPPED: &str = "已手动跳过，可重新导入";

impl Imports {
    fn lock(&self) -> MutexGuard<'_, Option<Current>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The same mutex decides whether cancellation or the first write wins.
    /// Never acquire Desk here. Never wait for pipe I/O while holding this lock.
    pub fn skip(&self, key: &Key) -> Res<bool> {
        let mut slot = self.lock();
        let Some(active) = slot.as_mut() else {
            return Ok(false);
        };
        if &active.key != key || active.phase != Phase::Reading {
            return Ok(false);
        }
        if let Some(child) = &mut active.child {
            if let Err(e) = child.kill() {
                // A worker that just finished can still be skipped before saving.
                if child.try_wait().map_err(err)?.is_none() {
                    return Err(format!("暂时无法停止识别，请重试。{e}"));
                }
            }
        }
        active.phase = Phase::Cancelled;
        Ok(true)
    }

    pub fn read(
        &self,
        key: Key,
        lib: &Library,
        picked: &Picked,
        exe: &Path,
        resources: &Path,
        notify: impl Fn(Progress),
    ) -> Res<ReadResult> {
        let job = self.start(key)?;
        notify(Progress {
            stage: Stage::Reading,
            page: 0,
            total: 0,
        });
        let result = lib.import_checked(
            &picked.path,
            &picked.subdir,
            picked.scan,
            |doc| job.extract(exe, resources, doc, &notify),
            || {
                job.seal()?;
                notify(Progress {
                    stage: Stage::Saving,
                    page: 0,
                    total: 0,
                });
                Ok(())
            },
        );
        job.finish(result)
    }

    fn start(&self, key: Key) -> Res<Job<'_>> {
        let mut slot = self.lock();
        if slot.is_some() {
            return Err("请等待上一份原件处理完成".into());
        }
        *slot = Some(Current {
            key,
            phase: Phase::Reading,
            child: None,
        });
        Ok(Job(self))
    }
}

/// Only the import thread owns this guard. No path can leave a live child for
/// the next token, including errors during request encoding or pipe decoding.
struct Job<'a>(&'a Imports);

impl Job<'_> {
    fn seal(&self) -> Res<()> {
        let mut slot = self.0.lock();
        let current = slot.as_mut().ok_or("识别任务已结束")?;
        if current.phase != Phase::Reading {
            return Err(SKIPPED.into());
        }
        current.phase = Phase::Saving;
        Ok(())
    }

    fn finish(self, result: Res<ReadResult>) -> Res<ReadResult> {
        // Close the skip window even on a no-op or an early error.
        let mut slot = self.0.lock();
        let current = slot.as_mut().ok_or("识别任务已结束")?;
        if current.phase == Phase::Cancelled {
            return Ok(ReadResult::skip(SKIPPED));
        }
        current.phase = Phase::Saving;
        result
    }

    fn extract(
        &self,
        exe: &Path,
        resources: &Path,
        doc: &Doc,
        notify: &impl Fn(Progress),
    ) -> Res<Pages> {
        let input = serde_json::to_vec(&(doc, resources)).map_err(err)?;
        let mut cmd = Command::new(exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.args(["--worker", "--progress"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let (stdin, stdout) = {
            let mut slot = self.0.lock();
            let current = slot.as_mut().ok_or("识别任务已结束")?;
            if current.phase != Phase::Reading {
                return Err(SKIPPED.into());
            }
            let child = current.child.insert(cmd.spawn().map_err(err)?);
            (
                child.stdin.take().ok_or("无法发送识别请求")?,
                child.stdout.take().ok_or("无法读取识别结果")?,
            )
        };
        // Close stdin after the request. The worker reads until EOF.
        {
            let mut pipe = stdin;
            pipe.write_all(&input).map_err(err)?;
        }
        let decoded = receive(BufReader::new(stdout), notify);
        let mut child = self
            .0
            .lock()
            .as_mut()
            .and_then(|c| c.child.take())
            .ok_or("识别任务已结束")?;
        if decoded.is_err() {
            let _ = child.kill();
        }
        let status = child.wait().map_err(err)?;
        if !status.success() {
            return Err("识别进程异常结束，请重试或手工录入".into());
        }
        decoded?
    }
}

impl Drop for Job<'_> {
    fn drop(&mut self) {
        let current = self.0.lock().take();
        if let Some(mut child) = current.and_then(|c| c.child) {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// One JSON object per progress line followed by one unterminated final result.
/// An incomplete stream must never be treated as successfully extracted pages.
fn receive(mut input: impl BufRead, notify: &impl Fn(Progress)) -> Res<Res<Pages>> {
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if input.read_until(b'\n', &mut buf).map_err(err)? == 0 {
            return Err("识别进程未返回完整结果".into());
        }
        if !buf.ends_with(b"\n") {
            return serde_json::from_slice(&buf)
                .map_err(|e| format!("识别进程未返回有效结果：{e}"));
        }
        let event: Progress = serde_json::from_slice(&buf).map_err(|_| "识别进度格式异常")?;
        if event.page == 0 || event.page > event.total || event.stage == Stage::Saving {
            return Err("识别进度超出原件范围".into());
        }
        notify(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lite::{tests::Temp, LiteProject};
    use std::{
        cell::{Cell, RefCell},
        fs,
        io::Cursor,
        time::Instant,
    };

    fn key(token: &str) -> Key {
        Key {
            session: "project".into(),
            month: "2026-11".into(),
            token: token.into(),
        }
    }

    #[test]
    fn cancellation_is_bound_to_one_session_month_and_token() -> Res<()> {
        let tasks = Imports::default();
        let job = tasks.start(key("one"))?;
        assert!(tasks.start(key("two")).is_err());
        assert!(!tasks.skip(&Key {
            session: "old".into(),
            ..key("one")
        })?);
        assert!(!tasks.skip(&Key {
            month: "2026-10".into(),
            ..key("one")
        })?);
        assert!(!tasks.skip(&key("two"))?);
        assert!(tasks.skip(&key("one"))?);
        assert!(!tasks.skip(&key("one"))?);
        assert!(job.seal().is_err());
        let skipped = job.finish(Err("interrupted".into()))?;
        assert_eq!(skipped.message, SKIPPED);
        assert_eq!(skipped.added, 0);
        let next = tasks.start(key("two"))?;
        assert!(!tasks.skip(&key("one"))?);
        next.seal()?;
        assert!(!tasks.skip(&key("two"))?);
        assert!(next.finish(Err("disk".into())).is_err());
        assert!(!tasks.skip(&key("two"))?);
        Ok(())
    }

    #[test]
    fn only_one_of_skip_and_save_can_win() -> Res<()> {
        let tasks = Imports::default();
        for _ in 0..32 {
            let job = tasks.start(key("race"))?;
            let (cancelled, saving) = std::thread::scope(|scope| {
                let skip = scope.spawn(|| tasks.skip(&key("race")).unwrap());
                let saving = job.seal().is_ok();
                (skip.join().unwrap(), saving)
            });
            assert_ne!(cancelled, saving);
            let result = job.finish(Ok(ReadResult::skip("sealed")))?;
            assert_eq!(result.message == SKIPPED, cancelled);
        }
        Ok(())
    }

    #[test]
    fn worker_lines_are_separate_from_final_json() -> Res<()> {
        let messages = RefCell::new(Vec::new());
        let pages = Pages {
            texts: vec!["x\ny".repeat(40000)],
            scanned: vec![1],
            ..Default::default()
        };
        let mut input = Vec::new();
        for stage in [Stage::Reading, Stage::Ocr] {
            serde_json::to_writer(
                &mut input,
                &Progress {
                    stage,
                    page: 1,
                    total: 1,
                },
            )
            .unwrap();
            input.push(b'\n');
        }
        let header = input.clone();
        assert!(receive(Cursor::new(header), &|_| {}).is_err());
        serde_json::to_writer(&mut input, &Ok::<_, String>(&pages)).unwrap();
        let output = receive(BufReader::with_capacity(11, Cursor::new(input)), &|event| {
            messages.borrow_mut().push(event.stage)
        })??;
        assert_eq!(messages.into_inner(), vec![Stage::Reading, Stage::Ocr]);
        assert_eq!(pages.texts, output.texts);
        for bad in [
            b"{".as_slice(),
            b"garbage\n",
            b"{\"stage\":\"ocr\",\"page\":9,\"total\":8}\n",
        ] {
            assert!(receive(bad, &|_| {}).is_err());
        }
        Ok(())
    }

    #[test]
    fn skip_before_launch_keeps_inbox_and_retry_possible() -> Res<()> {
        let temp = Temp::new()?;
        let p = LiteProject::create(&temp.0, "skip")?;
        let lib = p.select("2026-11")?;
        let file = lib.input_folder()?.join("again.pdf");
        let bytes = b"%PDF-1.4\n";
        fs::write(&file, bytes).map_err(err)?;
        let input = Picked {
            path: file.clone(),
            subdir: PathBuf::new(),
            scan: true,
        };
        let tasks = Imports::default();
        let before = lib.snapshot()?.rev;
        let r = tasks.read(
            key("early"),
            &lib,
            &input,
            Path::new("unused"),
            &temp.0,
            |p| {
                assert_eq!(p.stage, Stage::Reading);
                assert!(tasks.skip(&key("early")).unwrap());
            },
        )?;
        assert_eq!(r.message, SKIPPED);
        assert_eq!(before, lib.snapshot()?.rev);
        assert!(lib.scan()?.contains(&file));
        assert_eq!(fs::read(&file).map_err(err)?, bytes);
        Ok(())
    }

    #[test]
    #[ignore = "opt in with BANKDESK_LITE_EXE and BANKDESK_LITE_SCAN"]
    fn skip_live_worker_then_continue() -> Res<()> {
        // Verify cancellation through the real executable using a temporary project.
        let exe = PathBuf::from(std::env::var_os("BANKDESK_LITE_EXE").ok_or("missing executable")?);
        let scan = PathBuf::from(std::env::var_os("BANKDESK_LITE_SCAN").ok_or("missing sample")?);
        let resources = exe.parent().unwrap().join("resources");
        let temp = Temp::new()?;
        let p = LiteProject::create(&temp.0, "live")?;
        let lib = p.select("2026-11")?;
        let original = fs::read(&scan).map_err(err)?;
        let test_copy = temp.0.join("sample.pdf");
        fs::write(&test_copy, &original).map_err(err)?;
        let tasks = Imports::default();
        let picked = |path| Picked {
            path,
            subdir: PathBuf::new(),
            scan: false,
        };
        let day = |n: &str| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../docs/轻量版识别示例/A_连续日结")
                .join(n)
        };
        let prior = tasks.read(
            key("before"),
            &lib,
            &picked(day("42.htm")),
            &exe,
            &resources,
            |_| {},
        )?;
        assert_eq!(prior.added, 1);
        let before = lib.snapshot()?;
        let start = Cell::new(None);
        let target = std::env::var("BANKDESK_SKIP_AT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1);
        let result = tasks.read(
            key("scan"),
            &lib,
            &picked(test_copy.clone()),
            &exe,
            &resources,
            |msg| {
                if msg.stage == Stage::Ocr && msg.page == target && start.get().is_none() {
                    assert!(msg.total >= target);
                    eprintln!("received OCR {}/{}", msg.page, msg.total);
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    start.set(Some(Instant::now()));
                    assert!(tasks.skip(&key("scan")).unwrap());
                }
            },
        )?;
        eprintln!(
            "skip returned in {} ms",
            start.get().ok_or("no OCR event")?.elapsed().as_millis()
        );
        assert_eq!(result.message, SKIPPED);
        assert_eq!(result.added, 0);
        assert!(result.source.is_empty());
        assert!(tasks.lock().is_none());
        assert_eq!(before.rev, lib.snapshot()?.rev);
        assert_eq!(fs::read(&test_copy).map_err(err)?, original);
        assert!(!lib.input_folder()?.join("sample.pdf").exists());
        let saved = Cell::new(false);
        let next = tasks.read(
            key("after"),
            &lib,
            &picked(day("43.htm")),
            &exe,
            &resources,
            |msg| {
                assert!(!tasks.skip(&key("scan")).unwrap());
                if msg.stage == Stage::Saving {
                    saved.set(true);
                    assert!(!tasks.skip(&key("after")).unwrap());
                }
            },
        )?;
        assert!(saved.get());
        assert_eq!(next.added, 1);
        let s = lib.snapshot()?;
        assert_eq!(s.rows.len(), 2);
        assert!(s.rows.iter().any(|r| r.source == prior.source));
        Ok(())
    }
}
