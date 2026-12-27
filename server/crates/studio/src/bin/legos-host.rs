//! Holds the terminals of a Studio server, so that they go on while it restarts. Usage: legos-host <socket>

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let Some(socket) = std::env::args_os().nth(1) else {
        eprintln!("usage: legos-host <socket>");
        return std::process::ExitCode::FAILURE;
    };
    // SAFETY: both only change this process: its files are private, and a closed terminal does not end it.
    unsafe {
        libc::umask(0o077);
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
    }
    match infrastructure::spaces::host::serve(socket.as_ref()).await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("terminal host: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
