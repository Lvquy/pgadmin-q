use crate::models::server::{SshAuthMethod, SshConfig};
use async_trait::async_trait;
use russh::client;
use russh::keys::{key::PrivateKeyWithHashAlg, PublicKey};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::copy_bidirectional;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

struct ClientHandler;

#[async_trait]
impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &PublicKey,
    ) -> Result<bool, Self::Error> {
        // Accept host key for convenience in personal desktop client
        Ok(true)
    }
}

pub struct SshTunnelHandle {
    pub local_port: u16,
    task: JoinHandle<()>,
    session: Arc<Mutex<client::Handle<ClientHandler>>>,
}

impl SshTunnelHandle {
    pub async fn close(self) {
        self.task.abort();
        let sess = self.session.lock().await;
        let _ = sess
            .disconnect(russh::Disconnect::ByApplication, "", "en")
            .await;
    }
}

impl Drop for SshTunnelHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub async fn open_ssh_tunnel(
    ssh: &SshConfig,
    ssh_secret: &str,
    target_host: &str,
    target_port: u16,
    connect_timeout_secs: u64,
) -> Result<SshTunnelHandle, String> {
    if ssh.host.trim().is_empty() {
        return Err("SSH tunnel host is empty".to_string());
    }
    if ssh.username.trim().is_empty() {
        return Err("SSH tunnel username is empty".to_string());
    }

    let mut config = client::Config::default();
    if ssh.keep_alive_secs > 0 {
        config.keepalive_interval = Some(Duration::from_secs(ssh.keep_alive_secs));
    }
    config.inactivity_timeout = Some(Duration::from_secs(3600));
    let config = Arc::new(config);

    let addr = format!("{}:{}", ssh.host.trim(), ssh.port);
    let timeout_dur = Duration::from_secs(connect_timeout_secs.max(3));
    let mut session = tokio::time::timeout(timeout_dur, client::connect(config, addr, ClientHandler))
        .await
        .map_err(|_| format!("SSH connection timed out after {}s", timeout_dur.as_secs()))?
        .map_err(|e| format!("SSH connect failed: {e}"))?;

    let auth_ok = match ssh.auth_method {
        SshAuthMethod::Password => session
            .authenticate_password(&ssh.username, ssh_secret)
            .await
            .map_err(|e| format!("SSH password auth failed: {e}"))?,
        SshAuthMethod::IdentityFile => {
            if ssh.identity_file.trim().is_empty() {
                return Err("SSH identity file path is empty".to_string());
            }
            let passphrase = if ssh_secret.is_empty() {
                None
            } else {
                Some(ssh_secret)
            };
            let key_pair = russh_keys::load_secret_key(&ssh.identity_file, passphrase)
                .map_err(|e| format!("Failed to load SSH key '{}': {e}", ssh.identity_file))?;
            let key_with_alg = PrivateKeyWithHashAlg::new(Arc::new(key_pair), None)
                .map_err(|e| format!("Invalid SSH key algorithm: {e}"))?;
            session
                .authenticate_publickey(&ssh.username, key_with_alg)
                .await
                .map_err(|e| format!("SSH key auth failed: {e}"))?
        }
    };

    if !auth_ok {
        return Err("SSH authentication rejected by server".to_string());
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Failed to bind local tunnel port: {e}"))?;
    let local_port = listener
        .local_addr()
        .map_err(|e| format!("Failed to get local tunnel port: {e}"))?
        .port();

    let session = Arc::new(Mutex::new(session));
    let session_clone = Arc::clone(&session);
    let remote_host = target_host.to_string();

    let task = tokio::spawn(async move {
        loop {
            let Ok((mut inbound, peer_addr)) = listener.accept().await else {
                break;
            };
            let sess = Arc::clone(&session_clone);
            let r_host = remote_host.clone();
            tokio::spawn(async move {
                let channel = {
                    let guard = sess.lock().await;
                    guard
                        .channel_open_direct_tcpip(
                            r_host,
                            target_port as u32,
                            "127.0.0.1",
                            peer_addr.port() as u32,
                        )
                        .await
                };
                if let Ok(channel) = channel {
                    let mut stream = channel.into_stream();
                    let _ = copy_bidirectional(&mut inbound, &mut stream).await;
                }
            });
        }
    });

    Ok(SshTunnelHandle {
        local_port,
        task,
        session,
    })
}
