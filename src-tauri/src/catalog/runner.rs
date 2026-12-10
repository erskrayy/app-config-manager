use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
};

async fn read_limited(reader: impl AsyncRead + Unpin, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err("Превышен лимит вывода команды".into());
    }
    Ok(bytes)
}

pub async fn run(
    program: &str,
    args: &[&str],
    timeout: Duration,
    limit: usize,
) -> Result<String, String> {
    execute(program, args, timeout, limit, false).await
}

// pacman returns 1 with empty output when a query matches no packages.
pub async fn run_query(
    program: &str,
    args: &[&str],
    timeout: Duration,
    limit: usize,
) -> Result<String, String> {
    execute(program, args, timeout, limit, true).await
}

async fn execute(
    program: &str,
    args: &[&str],
    timeout: Duration,
    limit: usize,
    empty_query: bool,
) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Не удалось запустить {program}: {e}"))?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let result = tokio::time::timeout(timeout, async {
        tokio::try_join!(
            read_limited(stdout, limit),
            read_limited(stderr, limit),
            async { child.wait().await.map_err(|e| e.to_string()) }
        )
    })
    .await;
    match result {
        Ok(Ok((out, err, status))) => {
            if !status.success()
                && !(empty_query && status.code() == Some(1) && out.is_empty() && err.is_empty())
            {
                let detail: String = String::from_utf8_lossy(&err).chars().take(400).collect();
                return Err(format!("{program}: код выхода {status}. {detail}"));
            }
            String::from_utf8(out).map_err(|_| format!("{program}: вывод не в UTF-8"))
        }
        other => {
            let _ = child.kill().await;
            match other {
                Err(_) => Err(format!("Таймаут источника {program}")),
                Ok(Err(e)) => Err(format!("{program}: {e}")),
                _ => unreachable!(),
            }
        }
    }
}
