//! Runs the website's own converters, so that a file made here is the file the website makes.
//!
//! The script sees nothing but the text it is given. It has no files, no network, no clock and no chance, and it is
//! stopped when it takes too long or too much memory. A design may come from anyone, and so may what it does to a
//! converter.
use crate::patience::PATIENCE;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use rquickjs::{function::Args, Context, Ctx, Exception, Function, Runtime, TypedArray};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    cell::{Cell, RefCell},
    io::{Read, Write},
    rc::Rc,
    time::{Duration, Instant},
};

/// Built from the website by `scripts/build-trunk-files.mjs`.
const SCRIPT: &str = include_str!("circuit.js");
/// For an ordinary design. A large one gets up to three times as much, and three times as long: for every megabyte once
/// more. So whoever wants to keep a computer busy has to send a lot.
const MEMORY: usize = 768 * 1024 * 1024;
const MOST: usize = 3;
/// Threads that Rust starts have 2 MB of stack.
const STACK: usize = 1024 * 1024;
const TIME: Duration = Duration::from_secs(60);
const TOO_LONG: &str = "takes too long to convert";
/// No file inside a design is larger than this.
const UNPACKED: usize = 32 * 1024 * 1024;

struct Sandbox {
    context: Context,
    /// Kept to give memory back after a large design.
    runtime: Runtime,
    until: Rc<Cell<Instant>>,
}

thread_local! {
    /// Reading the script takes a moment, so every thread keeps the one it has.
    static SANDBOX: RefCell<Option<Sandbox>> = const { RefCell::new(None) };
}

type Bytes<'js> = TypedArray<'js, u8>;

fn copied<'js>(ctx: &Ctx<'js>, data: &Bytes<'js>) -> rquickjs::Result<Vec<u8>> {
    // SAFETY: no script runs until the copy is made.
    let bytes = unsafe { data.as_bytes() }.map(<[u8]>::to_vec);
    bytes.ok_or_else(|| Exception::throw_type(ctx, "bytes were expected"))
}

// What the script may ask of the program around it: arithmetic on text it has already.

fn digest(text: String) -> String {
    crate::code::hex(text.as_bytes())
}
fn hash<'js>(ctx: Ctx<'js>, data: Bytes<'js>) -> rquickjs::Result<Bytes<'js>> {
    let bytes = copied(&ctx, &data)?;
    TypedArray::new(ctx, Sha256::digest(&bytes).to_vec())
}
fn encode(ctx: Ctx<'_>, text: String) -> rquickjs::Result<Bytes<'_>> {
    TypedArray::new(ctx, text.into_bytes())
}
fn decode<'js>(ctx: Ctx<'js>, data: Bytes<'js>, strict: bool) -> rquickjs::Result<String> {
    match String::from_utf8(copied(&ctx, &data)?) {
        Ok(text) => Ok(text),
        Err(_) if strict => Err(Exception::throw_type(&ctx, "The text is not UTF-8.")),
        Err(broken) => Ok(String::from_utf8_lossy(broken.as_bytes()).into_owned()),
    }
}
/// In a browser both work on text whose letters stand for bytes.
fn to_base64(ctx: Ctx<'_>, text: String) -> rquickjs::Result<String> {
    let bytes: Option<Vec<u8>> = text.chars().map(|c| u8::try_from(c as u32).ok()).collect();
    bytes
        .map(|bytes| STANDARD.encode(bytes))
        .ok_or_else(|| Exception::throw_type(&ctx, "Only bytes can be encoded."))
}
fn from_base64(ctx: Ctx<'_>, text: String) -> rquickjs::Result<String> {
    let bytes = STANDARD.decode(text);
    bytes
        .map(|bytes| bytes.into_iter().map(char::from).collect())
        .map_err(|_| Exception::throw_type(&ctx, "The text is not Base64."))
}

/// `most` is what the script can use. A file that would become larger stops there.
fn inflate<'js>(ctx: Ctx<'js>, data: Bytes<'js>, most: usize) -> rquickjs::Result<Bytes<'js>> {
    let (packed, mut bytes) = (copied(&ctx, &data)?, Vec::new());
    let reader = DeflateDecoder::new(&packed[..]);
    reader
        .take(most.min(UNPACKED) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| Exception::throw_type(&ctx, "The file is damaged."))?;
    TypedArray::new(ctx, bytes)
}
fn deflate<'js>(ctx: Ctx<'js>, data: Bytes<'js>) -> rquickjs::Result<Bytes<'js>> {
    let mut writer = DeflateEncoder::new(Vec::new(), Compression::new(6));
    let packed = writer
        .write_all(&copied(&ctx, &data)?)
        .and_then(|()| writer.finish())
        .map_err(|_| Exception::throw_type(&ctx, "The file could not be packed."))?;
    TypedArray::new(ctx, packed)
}

fn lend(ctx: &Ctx<'_>) -> rquickjs::Result<()> {
    let world = ctx.globals();
    world.set("trunkDigest", Function::new(ctx.clone(), digest)?)?;
    world.set("trunkHash", Function::new(ctx.clone(), hash)?)?;
    world.set("trunkEncode", Function::new(ctx.clone(), encode)?)?;
    world.set("trunkDecode", Function::new(ctx.clone(), decode)?)?;
    world.set("trunkToBase64", Function::new(ctx.clone(), to_base64)?)?;
    world.set("trunkFromBase64", Function::new(ctx.clone(), from_base64)?)?;
    world.set("trunkInflate", Function::new(ctx.clone(), inflate)?)?;
    world.set("trunkDeflate", Function::new(ctx.clone(), deflate)?)?;
    // The same design gives the same file, today and tomorrow.
    ctx.eval::<(), _>("delete globalThis.Date; delete globalThis.performance; delete Math.random;")
}

impl Sandbox {
    fn new(script: &str) -> rquickjs::Result<Self> {
        let runtime = Runtime::new()?;
        runtime.set_memory_limit(MEMORY);
        runtime.set_max_stack_size(STACK);
        let until = Rc::new(Cell::new(Instant::now() + TIME));
        let limit = until.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() > limit.get())));
        let context = Context::full(&runtime)?;
        context.with(|ctx| {
            lend(&ctx)?;
            ctx.eval::<(), _>(script)
        })?;
        Ok(Sandbox {
            context,
            runtime,
            until,
        })
    }

    fn call(&self, name: &str, texts: &[&str], time: Duration) -> Result<Value, String> {
        let size: usize = texts.iter().map(|text| text.len()).sum();
        let share = (1 + size / (1024 * 1024)).min(MOST);
        self.runtime.set_memory_limit(share * MEMORY);
        self.until.set(Instant::now() + time * share as u32);
        self.context.with(|ctx| {
            let run = || -> rquickjs::Result<String> {
                let trunk: Function = ctx.globals().get("trunk")?;
                let mut arguments = Args::new(ctx.clone(), texts.len() + 1);
                arguments.push_arg(name)?;
                arguments.push_args(texts.iter().copied())?;
                trunk.call_arg(arguments)
            };
            let answer = run().map_err(|_| {
                ctx.catch();
                if Instant::now() > self.until.get() {
                    TOO_LONG.to_string()
                } else {
                    "is too large or too deeply nested to convert".to_string()
                }
            })?;
            serde_json::from_str(&answer)
                .map_err(|_| "could not be converted. Please report this".to_string())
        })
    }
}

/// Runs one converter. The error is the end of a sentence that begins with the name of the design.
pub fn call(name: &str, texts: &[&str]) -> Result<Value, String> {
    let begin = Instant::now();
    let answer = with(SCRIPT, name, texts, PATIENCE.allows(TIME, begin));
    if answer.as_ref().is_err_and(|why| why == TOO_LONG) {
        PATIENCE.lost(begin.elapsed(), Instant::now());
    }
    answer
}

fn with(script: &str, name: &str, texts: &[&str], time: Duration) -> Result<Value, String> {
    SANDBOX.with(|slot| {
        let mut slot = slot
            .try_borrow_mut()
            .map_err(|_| "is being converted already".to_string())?;
        let sandbox = match slot.take() {
            Some(sandbox) => sandbox,
            None => Sandbox::new(script).map_err(|_| {
                "cannot be converted, because this computer is out of memory".to_string()
            })?,
        };
        let answer = sandbox.call(name, texts, time);
        // After a failure nobody knows what the script left behind. The next design gets a new sandbox.
        if answer.is_ok() {
            if texts.iter().map(|text| text.len()).sum::<usize>() > 1024 * 1024 {
                sandbox.runtime.run_gc();
            }
            *slot = Some(sandbox);
        }
        answer
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alone(script: &str) -> Result<Value, String> {
        std::thread::scope(|scope| {
            scope
                .spawn(|| with(script, "x", &["text"], Duration::from_millis(300)))
                .join()
                .unwrap()
        })
    }

    #[test]
    fn the_script_of_the_website_starts() {
        let runtime = Runtime::new().unwrap();
        runtime.set_max_stack_size(STACK);
        Context::full(&runtime).unwrap().with(|ctx| {
            lend(&ctx).unwrap();
            let started = ctx.eval::<(), _>(SCRIPT);
            assert!(started.is_ok(), "{:?}", ctx.catch());
        });
    }

    #[test]
    fn a_script_reaches_nothing_and_ends() {
        let seen = alone(
            "globalThis.trunk = (...texts) => JSON.stringify([texts, ['require', 'process', 'fetch', 'std', 'os', 'print', 'console', 'setTimeout', 'XMLHttpRequest', 'performance', 'Date'].filter((name) => name in globalThis)])",
        );
        assert_eq!(seen.unwrap(), serde_json::json!([["x", "text"], []]));
        let start = Instant::now();
        assert_eq!(
            alone("globalThis.trunk = () => { for (;;); }").unwrap_err(),
            "takes too long to convert"
        );
        // Not even catching every error keeps a script alive.
        assert!(alone("globalThis.trunk = () => { for (;;) try { for (;;); } catch {} }").is_err());
        assert!(start.elapsed() < Duration::from_secs(10));
        for greedy in [
            "globalThis.trunk = () => { const all = []; for (;;) all.push(new Uint8Array(1 << 26)); }",
            "globalThis.trunk = () => { const deep = () => deep() + 1; return deep(); }",
        ] {
            assert!(alone(greedy).is_err(), "{greedy}");
        }
        assert_eq!(
            alone("globalThis.trunk = () => 'no JSON'").unwrap_err(),
            "could not be converted. Please report this"
        );
    }

    #[test]
    fn a_large_design_gets_more_time_but_not_without_end() {
        let (started, text) = (Instant::now(), "x".repeat(5 * 1024 * 1024));
        let endless = "globalThis.trunk = () => { for (;;); }";
        let answer = std::thread::scope(|scope| {
            let run = || with(endless, "x", &[&text], Duration::from_millis(200));
            scope.spawn(run).join().unwrap()
        });
        assert_eq!(answer, Err("takes too long to convert".into()));
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(600) && took < Duration::from_secs(10));
    }

    #[test]
    fn the_lent_functions_are_those_of_a_browser() {
        let script = "globalThis.trunk = () => JSON.stringify([trunkDigest('é'), [...trunkEncode('é€')], trunkDecode(new Uint8Array([195, 169, 255]), false), trunkToBase64('\\u0000\\u00ff'), [...trunkFromBase64('AP8=')].map((c) => c.charCodeAt(0)), [...trunkHash(new Uint8Array([1]))].length, (() => { try { trunkDecode(new Uint8Array([255]), true); } catch { return 'refused'; } })()])";
        assert_eq!(
            alone(script).unwrap(),
            serde_json::json!([
                "4a99557e4033c3539de2eb65472017cad5f9557f7a0625a09f1c3f6e2ba69c4c",
                [195, 169, 226, 130, 172],
                "é\u{fffd}",
                "AP8=",
                [0, 255],
                32,
                "refused"
            ])
        );
    }
}
