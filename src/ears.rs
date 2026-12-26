//! Hearing, with the recognizer that comes with Windows. It runs on this
//! machine: no sound leaves it, and the microphone is open only while `listen`
//! runs.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

use windows::Win32::Media::Speech::*;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::core::{IUnknown, Interface, PCWSTR, PWSTR, Result, w};

#[derive(Debug, PartialEq, Clone)]
pub enum Heard {
    /// The microphone is open.
    Ready,
    /// A guess at what is being said, which may still change.
    Partial(String),
    /// What was said up to a pause.
    Phrase(String),
}

pub enum Source {
    Microphone,
    /// A recording, for tests.
    Wave(PathBuf),
    /// Lines of `milliseconds<tab>partial|phrase<tab>words`, for tests of timing.
    Script(PathBuf),
}

/// Listens until told to stop, or until a recording ends.
pub fn listen(
    source: &Source,
    stop: &AtomicBool,
    tell: &dyn Fn(Heard),
) -> std::result::Result<(), String> {
    match source {
        Source::Script(path) => read_out(path, stop, tell).map_err(|e| e.to_string()),
        _ => recognize(source, stop, tell).map_err(|e| e.message()),
    }
}

fn read_out(path: &PathBuf, stop: &AtomicBool, tell: &dyn Fn(Heard)) -> std::io::Result<()> {
    let start = Instant::now();
    tell(Heard::Ready);
    for line in std::fs::read_to_string(path)?.lines() {
        let mut cells = line.splitn(3, '\t');
        let (Some(at), Some(kind), Some(words)) = (cells.next(), cells.next(), cells.next()) else {
            continue;
        };
        let at = Duration::from_millis(at.parse().unwrap_or(0));
        while start.elapsed() < at {
            if stop.load(SeqCst) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        tell(match kind {
            "partial" => Heard::Partial(words.into()),
            _ => Heard::Phrase(words.into()),
        });
    }
    Ok(())
}

fn recognize(source: &Source, stop: &AtomicBool, tell: &dyn Fn(Heard)) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let recognizer: ISpRecognizer =
            CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_INPROC_SERVER)?;
        let input: IUnknown = match source {
            Source::Wave(path) => {
                let stream: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_INPROC_SERVER)?;
                let path = windows::core::HSTRING::from(path.as_os_str());
                stream.BindToFile(PCWSTR(path.as_ptr()), SPFM_OPEN_READONLY, None, None, 0)?;
                stream.cast()?
            }
            _ => CoCreateInstance(&SpMMAudioIn, None, CLSCTX_INPROC_SERVER)?,
        };
        recognizer.SetInput(&input, true)?;
        let context = recognizer.CreateRecoContext()?;
        // Two bits that are always to be set go with every interest.
        let bit = |event: SPEVENTENUM| 1u64 << event.0;
        let interest = bit(SPEI_RECOGNITION)
            | bit(SPEI_HYPOTHESIS)
            | bit(SPEI_FALSE_RECOGNITION)
            | bit(SPEI_END_SR_STREAM)
            | 1 << 30
            | 1 << 33;
        context.SetNotifyWin32Event()?;
        context.SetInterest(interest, interest)?;
        let grammar = context.CreateGrammar(1)?;
        grammar.LoadDictation(PCWSTR::null(), SPLO_STATIC)?;
        // A phrase ends at a shorter pause than usual: more can follow it.
        let properties: ISpProperties = recognizer.cast()?;
        let _ = properties.SetPropertyNum(w!("ResponseSpeed"), 300);
        let _ = properties.SetPropertyNum(w!("ComplexResponseSpeed"), 450);
        grammar.SetDictationState(SPRS_ACTIVE)?;
        recognizer.SetRecoState(SPRST_ACTIVE)?;
        tell(Heard::Ready);
        'listening: while !stop.load(SeqCst) {
            let _ = context.WaitForNotifyEvent(50);
            loop {
                let (mut event, mut count) = (SPEVENT::default(), 0);
                context.GetEvents(1, &mut event, &mut count)?;
                if count == 0 {
                    break;
                }
                let kind = SPEVENTENUM(event._bitfield & 0xffff);
                if kind == SPEI_END_SR_STREAM {
                    break 'listening;
                }
                let has_result = [SPEI_RECOGNITION, SPEI_HYPOTHESIS, SPEI_FALSE_RECOGNITION];
                if !has_result.contains(&kind) || event.lParam.0 == 0 {
                    continue;
                }
                // The event hands over a reference that is ours to let go.
                let result = ISpRecoResult::from_raw(event.lParam.0 as *mut _);
                let mut text = PWSTR::null();
                if kind == SPEI_FALSE_RECOGNITION
                    || result
                        .GetText(0xffff_ffff, 0xffff_ffff, true, &mut text, None)
                        .is_err()
                    || text.is_null()
                {
                    continue;
                }
                let words = text.to_string().unwrap_or_default().trim().to_string();
                CoTaskMemFree(Some(text.0 as *const _));
                if !words.is_empty() {
                    tell(if kind == SPEI_HYPOTHESIS {
                        Heard::Partial(words)
                    } else {
                        Heard::Phrase(words)
                    });
                }
            }
        }
        let _ = recognizer.SetRecoState(SPRST_INACTIVE_WITH_PURGE);
    }
    Ok(())
}

fn words(phrase: &str) -> Vec<String> {
    phrase
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// "Stop" on its own is an order to the program, not something to think over.
pub fn says_stop(phrase: &str) -> bool {
    let words = words(phrase);
    let words: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| {
            !matches!(
                *w,
                "please" | "now" | "ok" | "okay" | "no" | "claude" | "it" | "that"
            )
        })
        .collect();
    matches!(
        words[..],
        ["stop"] | ["stop", "stop"] | ["cancel"] | ["abort"] | ["halt"] | ["stop", "everything"]
    )
}

/// Whether this takes something back, so that what is under way should pause.
pub fn takes_back(phrase: &str) -> bool {
    let words = words(phrase);
    let first = words.iter().take(3).any(|w| {
        matches!(
            w.as_str(),
            "no" | "wait" | "actually" | "stop" | "sorry" | "instead" | "hold"
        )
    });
    first
        || words
            .iter()
            .any(|w| matches!(w.as_str(), "don't" | "not" | "never" | "instead" | "undo"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SPDFID_WaveFormatEx, which the bindings leave out.
    const PLAIN_WAVE: windows::core::GUID =
        windows::core::GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);

    /// Speaks into a file with the voice that comes with Windows.
    fn speak(text: &str, file: &std::path::Path) -> Result<()> {
        use windows::Win32::Media::Audio::{WAVE_FORMAT_PCM, WAVEFORMATEX};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: 16_000,
                nAvgBytesPerSec: 32_000,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let stream: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_INPROC_SERVER)?;
            let file = windows::core::HSTRING::from(file.as_os_str());
            stream.BindToFile(
                PCWSTR(file.as_ptr()),
                SPFM_CREATE_ALWAYS,
                Some(&PLAIN_WAVE),
                Some(&format),
                0,
            )?;
            let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER)?;
            voice.SetOutput(&stream.cast::<IUnknown>()?, true)?;
            voice.Speak(&windows::core::HSTRING::from(text), 0, None)?;
            stream.Close()
        }
    }

    #[test]
    fn clear_speech_is_heard_as_it_was_said() {
        let file = std::env::temp_dir().join(format!("mach9-ears-{}.wav", std::process::id()));
        let mut right = 0;
        let mut all = 0;
        for said in [
            "Open the calculator and work out forty seven times eighty nine.",
            "In the job application, set years of experience to eight, then go to the next page.",
            "Actually no, make the start date February first instead, and do not submit it yet.",
            "Find the email from the landlord and tell me when the rent is due.",
        ] {
            if speak(said, &file).is_err() {
                println!("no voice on this machine: not tested");
                return;
            }
            let heard = std::cell::RefCell::new((String::new(), 0));
            let tell = |h: Heard| match h {
                Heard::Phrase(p) => heard.borrow_mut().0 += &format!("{p} "),
                Heard::Partial(_) => heard.borrow_mut().1 += 1,
                Heard::Ready => {}
            };
            let start = Instant::now();
            listen(&Source::Wave(file.clone()), &AtomicBool::new(false), &tell).unwrap();
            let (heard, guesses) = heard.into_inner();
            println!(
                "SAID  {said}\nHEARD {heard} ({guesses} guesses, {:?})",
                start.elapsed()
            );
            let heard = words(&heard);
            all += words(said).len();
            right += words(said).iter().filter(|w| heard.contains(w)).count();
            assert!(guesses > 0, "nothing was shown while it was being said");
        }
        let _ = std::fs::remove_file(&file);
        println!("{right} of {all} words");
        // Numbers come back as digits, which is as good.
        assert!(right * 100 >= all * 75, "{right} of {all} words");
    }

    #[test]
    fn stop_is_an_order_only_on_its_own() {
        for order in [
            "Stop.",
            "stop stop",
            "OK, stop now",
            "Cancel that",
            "stop it please",
        ] {
            assert!(says_stop(order), "{order}");
        }
        for other in [
            "stop the timer in the clock app",
            "find the bus stop",
            "cancel my order",
            "no",
            "",
        ] {
            assert!(!says_stop(other), "{other}");
        }
    }

    #[test]
    fn a_correction_is_told_from_an_addition() {
        for back in [
            "Actually make it February",
            "no the other one",
            "but don't submit it",
        ] {
            assert!(takes_back(back), "{back}");
        }
        for more in [
            "and then press next",
            "set the years to eight",
            "my notes are in the file",
        ] {
            assert!(!takes_back(more), "{more}");
        }
    }
}
