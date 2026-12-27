use clap::Parser;
use serde_json::Value;
use std::net::SocketAddr;
use std::path::PathBuf;

/// The amusic API server.
///
/// This is only what it needs in order to start. Everything else is a setting, which admins change in
/// the app.
#[derive(Debug, Clone, Parser)]
#[command(name = "server", version)]
pub struct Args {
    /// The folder for users, settings and libraries. The server writes here.
    #[arg(long, value_name = "FOLDER")]
    pub app_dir: PathBuf,

    /// The folder that has all the music. The server only reads it, and nothing outside it.
    ///
    /// Each library has its music in here, or in a folder inside.
    #[arg(long, value_name = "FOLDER")]
    pub media_root: PathBuf,

    /// The address and port to listen on.
    #[arg(long, value_name = "ADDRESS:PORT", default_value = "127.0.0.1:8000")]
    pub listen: SocketAddr,

    /// The port that people open the app on, if there's a web server in front of this one. The setting
    /// api.port overrides it.
    #[arg(long, value_name = "PORT")]
    pub public_port: Option<u16>,

    /// Saves a setting before starting, as an admin could in the app. Can be repeated.
    #[arg(short, long, value_name = "ID=VALUE", value_parser = parse_setting)]
    pub config: Vec<(String, Value)>,
}

impl Args {
    pub fn public_port(&self) -> u16 {
        self.public_port.unwrap_or(self.listen.port())
    }
}

/// The value is JSON, or else text, as in the app.
fn parse_setting(text: &str) -> Result<(String, Value), String> {
    let (id, value) = text.split_once('=').ok_or("it has to be ID=VALUE")?;
    let value = serde_json::from_str(value).unwrap_or_else(|_| value.into());
    Ok((id.into(), value))
}

#[cfg(test)]
impl Args {
    /// With everything in one folder, as in the container.
    pub fn test(dir: &std::path::Path) -> Self {
        let app_dir = dir.join("app");
        std::fs::create_dir_all(&app_dir).unwrap();
        let media_root = dir.join("media");
        std::fs::create_dir_all(&media_root).unwrap();
        Self {
            media_root,
            app_dir,
            listen: ([127, 0, 0, 1], 0).into(),
            public_port: Some(8080),
            config: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_command_line() {
        let parse = |args: &str| Args::try_parse_from(format!("server {args}").split(' '));
        let args = parse("--app-dir /a --media-root /m").unwrap();
        assert_eq!(args.listen.to_string(), "127.0.0.1:8000");
        assert_eq!(args.public_port(), 8000);
        let args =
            parse("--app-dir /a --media-root /m --public-port 3000 -c a.b=false --config c=d=e")
                .unwrap();
        assert_eq!(args.public_port(), 3000);
        let set = [("a.b".into(), json!(false)), ("c".into(), json!("d=e"))];
        assert_eq!(args.config, set);
        for bad in [
            "--listen [::]:80",
            "--app-dir /a --listen nope",
            "--app-dir /a --media-root /m -c x",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
