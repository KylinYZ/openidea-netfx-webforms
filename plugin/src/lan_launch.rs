use crate::{
    WebFormsPlugin,
    scanner::{directory, join_path},
    services,
};
use openidea_plugin::{
    Error,
    host::{self, Project},
};
use quick_xml::{
    Reader, Writer,
    events::{BytesEnd, BytesStart, Event},
};
use serde::Serialize;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    net::Ipv4Addr,
};

pub const SITE: &str = "OpenIDEA-LAN";

#[derive(Clone, Default)]
pub struct StartupOutput {
    text: String,
    pub reported: bool,
}

impl StartupOutput {
    pub fn push(&mut self, text: &str) {
        // A binding failure on stderr can arrive after readiness on stdout.
        if !self.reported && self.text.len() < 8192 {
            self.text.extend(text.chars().take(8192 - self.text.len()));
        }
    }

    pub fn ready(&self) -> bool {
        self.text.contains("IIS Express is running.")
    }

    pub fn registration_failed(&self) -> bool {
        self.registration_error_line().is_some()
    }

    fn registration_error_line(&self) -> Option<String> {
        self.text.lines().map(str::to_ascii_lowercase).find(|line| {
            (line.contains("failed to register url") || line.contains("无法注册 url"))
                && (line.contains("800700")
                    || line.contains("access is denied")
                    || line.contains("拒绝访问"))
        })
    }

    fn error_kind(&self) -> &'static str {
        let registration = self.registration_error_line();
        let text = registration
            .clone()
            .unwrap_or_else(|| self.text.to_ascii_lowercase());
        if text.contains("80070005")
            || text.contains("access is denied")
            || text.contains("拒绝访问")
        {
            if registration.is_some() {
                "registration_denied"
            } else {
                "access_denied"
            }
        } else if text.contains("0x80070020")
            || text.contains("0x800700b7")
            || text.contains("already in use")
            || text.contains("already exists")
            || text.contains("端口已被占用")
        {
            "conflict"
        } else {
            "unknown"
        }
    }

    pub fn failed(&self) -> bool {
        self.error_kind() != "unknown"
            || self
                .text
                .to_ascii_lowercase()
                .contains("unable to start iisexpress")
    }
}

pub fn report_startup_failure(url: &str, output: &StartupOutput) {
    let title = message(
        "IIS Express LAN startup failed",
        "IIS Express 局域网启动失败",
    );
    let guidance = match output.error_kind() {
        "registration_denied" => message(
            "Windows denied registration of the address. Ask an administrator to check the HTTP URL reservation (URL ACL) for this IPv4 address and port, then retry.",
            "Windows 拒绝注册该地址。请让管理员检查此 IPv4 和端口的 HTTP 地址保留权限（URL ACL），再重试。",
        ),
        "access_denied" => message(
            "IIS Express reported access denied. Check the Run or Debug console to see whether initialization or address registration failed.",
            "IIS Express 报告拒绝访问。请查看运行或调试控制台，确认失败发生在初始化还是地址注册阶段。",
        ),
        "conflict" => message(
            "The address or port is already registered or in use. Stop the conflicting site or choose another port.",
            "地址或端口已注册或被占用。请停止冲突站点，或换一个端口。",
        ),
        _ => message(
            "Check the Run or Debug console and verify that the IPv4 address still belongs to this computer before retrying.",
            "请查看运行或调试控制台，并确认 IPv4 仍是本机网卡地址后重试。",
        ),
    };
    show_error(&title, &format!("{url}\n\n{guidance}"));
}

pub fn report_config_failure(error: &Error) {
    if !matches!(error, Error::Cancelled) {
        show_error(
            &message("Check the LAN configuration", "检查局域网启动配置"),
            &error.to_string(),
        );
    }
}

fn show_error(title: &str, body: &str) {
    if host::confirm(title, body).is_err() {
        host::notify(openidea_plugin::NotificationLevel::Error, title, body);
    }
}

pub fn message(english: &str, chinese: &str) -> String {
    if services::is_chinese_locale() {
        chinese
    } else {
        english
    }
    .into()
}

pub fn parse_address(value: &str) -> Result<Ipv4Addr, Error> {
    usable_ipv4(value).ok_or_else(|| {
        Error::Failed(message(
            "Enter your network adapter's IPv4 address. Use ipconfig to find it.",
            "请填写本机网卡的 IPv4 地址。可运行 ipconfig 查看。",
        ))
    })
}

fn usable_ipv4(value: &str) -> Option<Ipv4Addr> {
    value
        .parse::<Ipv4Addr>()
        .ok()
        .filter(|ip| !ip.is_loopback() && (1..224).contains(&ip.octets()[0]))
}

#[derive(Debug, Serialize)]
pub(crate) struct AdapterAddress {
    pub address: Ipv4Addr,
    adapter: Option<String>,
}

fn parse_ipconfig(output: &str) -> Vec<AdapterAddress> {
    let mut adapter = None;
    let mut addresses: Vec<AdapterAddress> = Vec::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        if !line.starts_with(char::is_whitespace) {
            adapter = line
                .trim()
                .strip_suffix([':', '：'])
                // The host decodes stdout as UTF-8. Use just the address for an OEM name it can't decode.
                .filter(|name| !name.contains('\u{fffd}'));
            continue;
        }
        let Some((label, value)) = line.split_once([':', '：']) else {
            continue;
        };
        if !label.contains("IPv4") {
            continue;
        }
        if let Some(address) = usable_ipv4(value.trim().split('(').next().unwrap_or("").trim())
            && !addresses.iter().any(|entry| entry.address == address)
        {
            addresses.push(AdapterAddress {
                address,
                adapter: adapter.map(str::to_owned),
            });
        }
    }
    addresses
}

pub(crate) fn detect_addresses(project: Option<&Project>) -> Result<Vec<AdapterAddress>, Error> {
    let output = host::run_command(&host::Command::new("ipconfig.exe"), project, None)?;
    if output.status != Some(0) {
        return Err(Error::Failed(
            "ipconfig.exe did not complete successfully.".into(),
        ));
    }
    Ok(parse_ipconfig(&output.stdout))
}

pub(crate) fn validate_current_address(
    project: Option<&Project>,
    address: Ipv4Addr,
) -> Result<(), Error> {
    match detect_addresses(project) {
        Ok(addresses) if !addresses.iter().any(|entry| entry.address == address) => {
            Err(Error::Failed(message(
                "The saved IPv4 address is no longer assigned to this computer. Open the run configuration and detect or enter the current address before retrying.",
                "保存的 IPv4 地址已不在本机。请打开运行配置，重新检测或手动填写当前地址后再试。",
            )))
        }
        Err(Error::Cancelled) => Err(Error::Cancelled),
        // Manual entry also works when optional process permission or discovery is unavailable.
        _ => Ok(()),
    }
}

pub fn prepare(
    plugin: &mut WebFormsPlugin,
    project: Option<&Project>,
    config_id: &str,
    bitness: &str,
    web_dir: &str,
    address: Ipv4Addr,
    port: u16,
) -> Result<String, Error> {
    let env = services::health(plugin, project, false)?;
    let exe = env["iisExpress"][bitness].as_str().filter(|path| !directory(path).is_empty())
        .ok_or_else(|| Error::Failed(message(
            "Install IIS Express for the selected architecture or choose an installed architecture in the run configuration.",
            "请安装所选位数的 IIS Express，或在运行配置中改选已安装的位数。",
        )))?;
    let template_path = join_path(
        directory(exe),
        "config/templates/PersonalWebServer/applicationhost.config",
    );
    let template = host::fs::read_bytes(&template_path).map_err(|error| {
        let guidance = if matches!(error, Error::Denied(_)) {
            message(
                "Allow reading the IIS Express template under Settings → Plugins → WebForms permissions, then retry. If the installation is outside the listed paths, use an existing applicationhost.config site.",
                "请在「设置 → 插件 → WebForms 权限」允许读取 IIS Express 模板后重试。如果安装位置不在权限列表中，请使用已有的 applicationhost.config 站点。",
            )
        } else {
            message("Could not read the IIS Express template. Check the installation and retry.", "无法读取 IIS Express 模板。请检查安装后重试。")
        };
        Error::Failed(format!("{guidance}\n{error}"))
    })?;
    let template =
        std::str::from_utf8(&template).map_err(|error| config_error(&error.to_string()))?;
    let xml = generate(template, web_dir, address, port)
        .map_err(|error| config_error(&error.to_string()))?;
    // IIS Express can read the file again while running. Changed settings need a new file.
    let mut hash = DefaultHasher::new();
    (config_id, bitness, &xml).hash(&mut hash);
    let filename = format!("iis-lan-{:016x}.config", hash.finish());
    let path = join_path(
        &host::fs::plugin_dir().map_err(|error| config_error(&error.to_string()))?,
        &filename,
    );
    match host::fs::read_bytes(&path) {
        Ok(existing) if existing == xml => (),
        Ok(_) => return Err(config_error("The generated filename is already in use.")),
        // API 1.21 reports a failed filesystem canonicalization as Invalid.
        Err(Error::Invalid(detail)) if detail.ends_with(": no such file") => {
            host::fs::write_bytes(&path, &xml).map_err(|error| config_error(&error.to_string()))?;
        }
        Err(Error::NotFound(_)) => {
            host::fs::write_bytes(&path, &xml).map_err(|error| config_error(&error.to_string()))?
        }
        Err(error) => return Err(config_error(&error.to_string())),
    }
    Ok(path)
}

fn config_error(detail: &str) -> Error {
    let guidance = message(
        "Could not prepare the LAN site configuration. Check that the IIS Express template and plugin data directory are available, then retry.",
        "无法生成局域网站点配置。请检查 IIS Express 模板和插件数据目录后重试。",
    );
    Error::Failed(format!("{guidance}\n{detail}"))
}

fn generate(
    template: &str,
    web_dir: &str,
    address: Ipv4Addr,
    port: u16,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if web_dir.chars().any(char::is_control) {
        return Err("Invalid Web directory.".into());
    }
    let mut reader = Reader::from_str(template.trim_start_matches('\u{feff}'));
    let mut writer = Writer::new(Vec::new());
    let mut path = Vec::new();
    let mut skipped = None;
    let mut written_site = false;
    let mut closed_sites = false;
    loop {
        let event = reader.read_event()?;
        let in_sites = path.iter().map(String::as_str).eq([
            "configuration",
            "system.applicationHost",
            "sites",
        ]);
        match &event {
            Event::Start(tag) => {
                let name = tag.name();
                if in_sites && name.as_ref() == "site" {
                    if !written_site {
                        write_site(&mut writer, web_dir, address, port)?;
                        written_site = true;
                    }
                    skipped = Some(path.len());
                }
                path.push(name.as_ref().to_owned());
                if skipped.is_some() {
                    continue;
                }
            }
            Event::Empty(tag) if in_sites && tag.name().as_ref() == "site" => {
                if !written_site {
                    write_site(&mut writer, web_dir, address, port)?;
                    written_site = true;
                }
                continue;
            }
            Event::End(tag) => {
                path.pop();
                if let Some(depth) = skipped {
                    if path.len() == depth {
                        skipped = None;
                    }
                    continue;
                }
                if in_sites && tag.name().as_ref() == "sites" {
                    if closed_sites {
                        return Err("Duplicate IIS sites section.".into());
                    }
                    if !written_site {
                        write_site(&mut writer, web_dir, address, port)?;
                    }
                    closed_sites = true;
                }
            }
            Event::DocType(_) => {
                return Err("IIS template must not contain a document type.".into());
            }
            Event::Eof => break,
            _ if skipped.is_some() => continue,
            _ => (),
        }
        writer.write_event(event)?;
    }
    if !closed_sites || !path.is_empty() {
        return Err("Missing or incomplete IIS sites section.".into());
    }
    Ok(writer.into_inner())
}

fn tag<'a>(name: &'a str, attributes: &[(&str, &str)]) -> BytesStart<'a> {
    let mut tag = BytesStart::new(name);
    tag.extend_attributes(attributes.iter().copied());
    tag
}

fn write_site(
    writer: &mut Writer<Vec<u8>>,
    web_dir: &str,
    address: Ipv4Addr,
    port: u16,
) -> std::io::Result<()> {
    writer.write_event(Event::Start(tag(
        "site",
        &[("name", SITE), ("id", "1"), ("serverAutoStart", "true")],
    )))?;
    writer.write_event(Event::Start(tag(
        "application",
        &[("path", "/"), ("applicationPool", "Clr4IntegratedAppPool")],
    )))?;
    writer.write_event(Event::Empty(tag(
        "virtualDirectory",
        &[("path", "/"), ("physicalPath", web_dir)],
    )))?;
    writer.write_event(Event::End(BytesEnd::new("application")))?;
    writer.write_event(Event::Start(BytesStart::new("bindings")))?;
    for binding in [format!("*:{port}:localhost"), format!("{address}:{port}:")] {
        writer.write_event(Event::Empty(tag(
            "binding",
            &[("protocol", "http"), ("bindingInformation", &binding)],
        )))?;
    }
    writer.write_event(Event::End(BytesEnd::new("bindings")))?;
    writer.write_event(Event::End(BytesEnd::new("site")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::parse_applicationhost_config;

    const TEMPLATE: &str = r#"<configuration><system.applicationHost><sites>
        <site name="Old" id="1"><bindings><binding protocol="https" bindingInformation="*:443:old"/></bindings></site>
        <site name="Unused" id="2"/><siteDefaults/><applicationDefaults applicationPool="Clr4IntegratedAppPool"/>
        </sites></system.applicationHost></configuration>"#;

    #[test]
    fn parses_ipv4_fields_in_localized_ipconfig() {
        let address = Ipv4Addr::new(192, 168, 1, 5);
        let secondary = Ipv4Addr::new(10, 0, 0, 4);
        let output = format!(
            "Windows IP Configuration\r\n\r\nEthernet adapter Dock:\r\n   IPv4 Address. . . : {address}(Preferred)\r\n   Default Gateway . : 192.168.1.1\r\n   Subnet Mask . . . : 255.255.255.0\r\n   IPv6 Address. . . : fe80::1\r\n\r\n无线局域网适配器 WLAN：\r\n   IPv4 地址 . . . . : {secondary}\r\n   IPv4 地址 . . . . : {address}\r\n\r\nEthernet adapter Offline:\r\n   Media State . . . : Media disconnected"
        );
        let candidates = parse_ipconfig(&output);
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].address, address);
        assert_eq!(
            candidates[0].adapter.as_deref(),
            Some("Ethernet adapter Dock")
        );
        assert_eq!(candidates[1].address, secondary);
        assert_eq!(
            candidates[1].adapter.as_deref(),
            Some("无线局域网适配器 WLAN")
        );
    }

    #[test]
    fn stale_lan_address_is_rejected_before_startup() {
        use openidea_plugin::{Plugin, ProcessOutput, mock::MockHost};
        use serde_json::json;

        let mock = MockHost::install().with_capabilities(&["process:ipconfig.exe", "project.read"]);
        mock.set_locale("en");
        let saved = Ipv4Addr::new(192, 168, 1, 5);
        let current = Ipv4Addr::new(192, 168, 2, 5);
        mock.on_process("ipconfig.exe", move |args, _| {
            assert!(args.is_empty());
            Ok(ProcessOutput {
                status: Some(0),
                stdout: format!("Ethernet adapter Dock:\r\n   IPv4 Address. . . : {current}\r\n"),
                stderr: String::new(),
            })
        });
        assert!(validate_current_address(None, current).is_ok());
        let snapshot = json!({"id":"fixture","mode":"debug","params":{
            "allowLan":"true","lanAddress":saved,"webDir":"/Fixture","port":"8080","buildMode":"none"
        }});
        let result = WebFormsPlugin::default().run_command(
            "prepare-run-config",
            &mock.invocation(),
            Some(&snapshot.to_string()),
        );
        assert!(
            matches!(&result, Err(Error::Failed(message)) if message.contains("no longer assigned")),
            "{result:?}"
        );
    }

    #[test]
    fn directory_lan_reuses_existing_netfxdbg_site_mode() {
        use openidea_plugin::{Plugin, ProcessOutput, mock::MockHost};
        use serde_json::{Value, json};

        const TEMPLATE_PATH: &str =
            "/IIS/config/templates/PersonalWebServer/applicationhost.config";
        let grant = format!("fs.read:{TEMPLATE_PATH}");
        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "process:netfxdbg",
            "events",
            &grant,
        ]);
        mock.add_external_file(TEMPLATE_PATH, TEMPLATE);
        mock.on_process("netfxdbg", |args, _| {
            Ok(ProcessOutput {
                status: Some(0),
                stdout: if args == ["--version"] {
                    "netfxdbg 0.4.1"
                } else {
                    r#"{"iisExpress":{"x86":"/IIS/iisexpress.exe"}}"#
                }
                .into(),
                stderr: String::new(),
            })
        });
        let mut plugin = WebFormsPlugin::default();
        let first_ip = Ipv4Addr::new(192, 168, 1, 5).to_string();
        let mut config = json!({"id":"fixture","mode":"run","params":{
            "allowLan":"true","lanAddress":first_ip,"webDir":"/Fixture","port":"8080",
            "startPath":"/Default.aspx","buildMode":"none"
        }});
        let mut launch = |config: &Value| -> Value {
            let result = plugin
                .run_command(
                    "prepare-run-config",
                    &mock.invocation(),
                    Some(&config.to_string()),
                )
                .unwrap()
                .unwrap();
            serde_json::from_str(&result).unwrap()
        };
        let first = launch(&config);
        let first_path = first["args"][4].as_str().unwrap();
        let first_xml = host::fs::read_bytes(first_path).unwrap();
        assert_eq!(first["args"][3], "--config");
        assert_eq!(first["args"][6], SITE);
        assert_eq!(
            first["params"]["launchUrl"],
            "http://localhost:8080/Default.aspx"
        );
        assert_eq!(
            first["params"]["lanUrl"],
            format!("http://{first_ip}:8080/Default.aspx")
        );

        config["mode"] = json!("debug");
        assert_eq!(launch(&config)["args"], first["args"]);
        config["params"]["lanAddress"] = json!(Ipv4Addr::new(192, 168, 1, 6).to_string());
        assert_ne!(launch(&config)["args"][4], first_path);
        assert_eq!(host::fs::read_bytes(first_path).unwrap(), first_xml);
        config["params"]["allowLan"] = json!("false");
        let disabled = launch(&config);
        assert_eq!(disabled["args"][3], "--path");
        assert_eq!(disabled["params"]["lanUrl"], "");
    }

    #[test]
    fn replaces_template_sites_and_retains_defaults() {
        let directory = r#"C:\Dev\测试 & Samples"#;
        let xml = String::from_utf8(
            generate(TEMPLATE, directory, Ipv4Addr::new(192, 168, 1, 5), 8080).unwrap(),
        )
        .unwrap();
        let sites = parse_applicationhost_config("app.config", &xml);
        assert_eq!(sites.len(), 1);
        assert_eq!(sites[0].name, SITE);
        assert_eq!(sites[0].physical_path, directory);
        assert_eq!(
            sites[0]
                .bindings
                .iter()
                .map(|v| v.binding_information.as_str())
                .collect::<Vec<_>>(),
            [
                "*:8080:localhost".to_owned(),
                format!("{}:8080:", Ipv4Addr::new(192, 168, 1, 5))
            ]
        );
        assert!(xml.contains(r#"<applicationDefaults applicationPool="Clr4IntegratedAppPool"/>"#));
        assert!(!xml.contains("Unused"));
    }

    #[test]
    fn rejects_unsafe_inputs_and_distinguishes_startup_errors() {
        let _mock = openidea_plugin::mock::MockHost::install();
        for address in [
            "",
            "0.0.0.0",
            "127.0.0.2",
            "255.255.255.255",
            "224.0.0.1",
            "192.0.2.01",
            "2001:db8::1",
        ] {
            assert!(parse_address(address).is_err(), "{address}");
        }
        let ip = parse_address("192.0.2.25").unwrap();
        assert!(generate("<configuration/>", "C:/Dev", ip, 8080).is_err());
        assert!(
            generate(
                "<!DOCTYPE configuration><configuration/>",
                "C:/Dev",
                ip,
                8080
            )
            .is_err()
        );
        let mut permission = StartupOutput::default();
        permission.push("Failed to register URL (0x8007");
        permission.push("0005)");
        assert_eq!(permission.error_kind(), "registration_denied");
        let mut initialization = StartupOutput::default();
        initialization.push("Error (rc=80070005) in UlInitialize. Exiting");
        assert_eq!(initialization.error_kind(), "access_denied");
        let mut failed = StartupOutput::default();
        failed.push("Unable to start iisexpress.");
        assert!(failed.failed());
        let mut conflict = StartupOutput::default();
        conflict.push("The process cannot access the file (0x80070020)");
        assert_eq!(conflict.error_kind(), "conflict");
        let mut ready = StartupOutput::default();
        ready.push("IIS Express is running.\r\n");
        assert!(ready.ready());
        ready.push("Failed to register URL (0x80070005)\r\n");
        assert!(ready.registration_failed());
    }
}
