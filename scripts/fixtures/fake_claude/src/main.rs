use std::{
    env,
    io::{self, Write},
    process::Command,
    thread,
    time::Duration,
};

fn hang() -> ! {
    loop {
        thread::sleep(Duration::from_secs(60));
    }
}

fn main() -> io::Result<()> {
    let arg = env::args_os().nth(1).unwrap_or_default();
    if arg == "--fake-grandchild" {
        hang();
    }
    let auth = arg == "auth";
    let mode = env::var("FAKE_CLAUDE_MODE").unwrap_or_default();
    if auth && mode == "signed-out" {
        println!(r#"{{"loggedIn":false}}"#);
        return Ok(());
    }
    // Intentionally orphan this process, including inherited output handles.
    let _child = Command::new(env::current_exe()?)
        .arg("--fake-grandchild")
        .spawn()?;
    if auth {
        if mode == "auth-timeout" {
            hang();
        }
        println!(r#"{{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"max"}}"#);
        return Ok(());
    }
    if mode == "before" {
        hang();
    }
    println!(
        r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"fixture"}}]}}}}"#
    );
    io::stdout().flush()?;
    if mode == "during" {
        hang();
    }
    println!(r#"{{"type":"result","subtype":"success","is_error":false}}"#);
    Ok(())
}
