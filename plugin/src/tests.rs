use super::*;
use openidea_plugin::details::Details;
use openidea_plugin::mock::MockHost;
use openidea_plugin::project_view::{NodeKind, ProjectionKind};
use openidea_plugin::syntax::{FoldKind, Highlight};
use openidea_plugin::views::{Body, ViewEvent, Views};
use openidea_plugin::{Error, NotificationLevel, ProcessOutput};
use serde_json::json;

const ROOT: &str = "/Work";
const WEB: &str = "/Work/Portal";
const PROJECT: &str = "/Work/Portal/Portal.csproj";
const CONFIG: &str = "/Work/.vs/config/applicationhost.config";
const CSPROJ: &str = r#"<Project><PropertyGroup><TargetFrameworkVersion>v4.8</TargetFrameworkVersion>
    <IISUrl>http://localhost:8080/</IISUrl><UseIISExpress>true</UseIISExpress>
    <Use64BitIISExpress>TRUE</Use64BitIISExpress><AssemblyName>Portal.Web</AssemblyName></PropertyGroup>
    <Target Name='BeforeBuild'><TransformXml Source='Web.config'/></Target></Project>"#;
const SITE: &str = r#"<configuration><system.applicationHost><sites><site name="Portal">
 <application path="/"><virtualDirectory path="/" physicalPath="C:\Old\Portal"/></application>
 <application path="/child"><virtualDirectory path="/" physicalPath="C:\Old\Child"/></application>
 <bindings><binding protocol="http" bindingInformation="*:8080:localhost"/>
 <binding protocol="https" bindingInformation="[::1]:44300:"/></bindings></site></sites></system.applicationHost></configuration>"#;

fn workspace() -> MockHost {
    let mock = MockHost::install().with_capabilities(&[
        "project.read",
        "storage",
        "events",
        "process:netfxdbg",
        "editor.read",
    ]);
    mock.set_project_root(Some(ROOT));
    mock.add_file(PROJECT, CSPROJ);
    mock.add_file(&format!("{WEB}/Web.config"), "<configuration/>");
    mock.add_file(CONFIG, SITE);
    mock.on_process("netfxdbg", |args, _| {
        Ok(netfx_success(if args == ["--version"] {
            "netfxdbg 0.4.0"
        } else {
            ""
        }))
    });
    mock
}

fn netfx_success(stdout: &str) -> ProcessOutput {
    ProcessOutput {
        status: Some(0),
        stdout: stdout.into(),
        stderr: String::new(),
    }
}

#[test]
fn solution_resolves_csproj_relative_to_solution_and_skips_folders() {
    let content = "\u{feff}Project(\"{OLD}\") = \"Web\", \"..\\Portal\\Portal.CSPROJ\", \"{ID}\"\n\
        Project(\"{2150e333-8fdc-42a3-9474-1a3956d46de8}\") = \"Folder\", \"fake.csproj\", \"{ID}\"\n\
        Project(\"{OLD}\") = \"VB\", \"VB.vbproj\", \"{ID}\"";
    let solution = scanner::parse_sln(r"C:\Work\Solutions\Demo.sln", content);
    assert_eq!(solution.name, "Demo");
    assert_eq!(solution.project_paths, [r"C:\Work\Portal\Portal.CSPROJ"]);
}

#[test]
fn project_guid_detection_is_case_insensitive_and_ignores_comments() {
    let project = scanner::parse_csproj(PROJECT, "\u{feff}<Project><!--<Target Name='BeforeBuild'><TransformXml/></Target>--><ProjectTypeGuids>\n{349c5851-65df-11da-9384-00065b846f21}; {other}</ProjectTypeGuids></Project>", false).unwrap();
    assert_eq!(project.name, "Portal");
    assert!(!project.has_before_build_transform);
    assert!(scanner::parse_csproj(PROJECT, "<Project><!--<ProjectTypeGuids>{349C5851-65DF-11DA-9384-00065B846F21}</ProjectTypeGuids>--></Project>", true).is_none());
}

#[test]
fn project_config_and_framework_detection_extracts_build_metadata() {
    let web = scanner::parse_csproj(PROJECT, CSPROJ, true).unwrap();
    assert_eq!(web.target_framework.as_deref(), Some("v4.8"));
    assert_eq!(web.iis_url.as_deref(), Some("http://localhost:8080/"));
    assert_eq!(web.port, Some(8080));
    assert_eq!(web.use_64_bit_iis_express, Some(true));
    assert_eq!(web.assembly_name.as_deref(), Some("Portal.Web"));
    assert!(web.has_before_build_transform);
    assert!(web.before_build_warning.unwrap().contains("Safe Build"));
    let v45 = "<Project><TargetFrameworkVersion>V4.5</TargetFrameworkVersion><Target Name=\"BeforeBuild\"><Copy DestinationFiles=\"Web.config\"/></Target></Project>";
    assert!(
        scanner::parse_csproj(PROJECT, v45, true)
            .unwrap()
            .has_before_build_transform
    );
    assert!(scanner::parse_csproj(PROJECT, v45, false).is_none());
    assert!(scanner::parse_csproj(PROJECT, r#"<Project Sdk="Microsoft.NET.Sdk.Web"><TargetFramework>net8.0</TargetFramework></Project>"#, true).is_none());
}

#[test]
fn parses_large_legacy_csproj_in_under_100_ms() {
    use std::fmt::Write;
    use std::time::{Duration, Instant};

    let mut content = String::from(concat!(
        "\u{feff}<Project>\n",
        "<!-- <AssemblyName>Ignored</AssemblyName><IISUrl>http://wrong/</IISUrl> -->\n",
        "<PropertyGroup><ProjectTypeGuids>{349C5851-65DF-11DA-9384-00065B846F21}</ProjectTypeGuids>\n",
        "<TargetFrameworkVersion>v4.<!-- legacy -->5</TargetFrameworkVersion>\n",
        "<IISUrl>http://localhost:8123/</IISUrl><Use64BitIISExpress>false</Use64BitIISExpress>\n",
        "<AssemblyName>Portal &amp; Reports</AssemblyName></PropertyGroup>\n<ItemGroup>\n",
    ));
    for index in 0..4_850 {
        writeln!(content, r#"<Compile Include="Modules\Reporting\LegacyWebForms\CustomerReports\Page{index:04}.aspx.cs">"#).unwrap();
        writeln!(
            content,
            "<DependentUpon>Page{index:04}.aspx</DependentUpon></Compile>"
        )
        .unwrap();
        writeln!(content, r#"<Content Include="Modules\Reporting\LegacyWebForms\CustomerReports\Page{index:04}.aspx" />"#).unwrap();
    }
    content.push_str("</ItemGroup>\n<Target Name='BeforeBuild'><TransformXml Source='Web.config'/></Target>\n</Project>");
    assert!(content.len() > 1_048_576);
    assert!(content.lines().count() > 14_500);
    let start = Instant::now();
    let web = scanner::parse_csproj(PROJECT, &content, false).unwrap();
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_millis(100),
        "parse took {elapsed:?}"
    );
    assert_eq!(web.name, "Portal");
    assert_eq!(web.project_path, PROJECT);
    assert_eq!(web.web_dir, WEB);
    assert_eq!(web.target_framework.as_deref(), Some("v4.5"));
    assert_eq!(web.iis_url.as_deref(), Some("http://localhost:8123/"));
    assert_eq!(web.port, Some(8123));
    assert_eq!(web.use_64_bit_iis_express, Some(false));
    assert_eq!(web.assembly_name.as_deref(), Some("Portal & Reports"));
    assert!(web.has_before_build_transform);
    assert_eq!(
        web.before_build_warning.as_deref(),
        Some("BeforeBuild can modify Web.config. Use Safe Build to skip this hook.")
    );
}

#[test]
fn app_host_uses_root_application_and_detects_stale_paths() {
    let content = format!(
        "\u{feff}<!-- apostrophe ' and fake <sites><site name='Ignored'/></sites> -->{SITE}"
    );
    let mut sites = scanner::parse_applicationhost_config(CONFIG, &content);
    let web = scanner::parse_csproj("C:/Work/Portal/Portal.csproj", CSPROJ, true).unwrap();
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[0].physical_path, r"C:\Old\Portal");
    assert_eq!(sites[0].bindings[0].host.as_deref(), Some("localhost"));
    assert_eq!(
        sites[0].bindings[1].url.as_deref(),
        Some("https://[::1]:44300")
    );
    scanner::validate_sites_against_projects(&mut sites, std::slice::from_ref(&web));
    assert!(sites[0].physical_path_mismatch);
    assert_eq!(sites[0].expected_dir.as_deref(), Some("C:/Work/Portal"));
    sites[0].physical_path = r"c:\WORK\a\..\PORTAL\.\".into();
    scanner::validate_sites_against_projects(&mut sites, &[web]);
    assert!(!sites[0].physical_path_mismatch);
    assert!(sites[0].mismatch_warning.is_none());
}

#[test]
fn scan_probes_only_direct_solution_app_host_configs() {
    let mock = MockHost::install().with_capabilities(&["project.read", "process:netfxdbg"]);
    mock.set_project_root(Some(ROOT));
    mock.add_file("/Work/Solutions/Portal.sln", "");
    let configs = [
        "/Work/.vs/Portal/config/applicationhost.config",
        "/Work/Solutions/.vs/Portal/config/applicationhost.config",
    ];
    mock.add_file("/Work/.vs/Unrelated/config/applicationhost.config", SITE);
    for config in configs {
        mock.add_file(config, SITE);
    }
    mock.on_process("netfxdbg", |args, _| {
        panic!("unexpected netfxdbg call: {args:?}")
    });
    let project = mock.invocation().project().unwrap();
    let scan = scanner::scan_workspace(&project);
    assert_eq!(scan.sites.len(), configs.len());
    for config in configs {
        assert!(
            scan.sites
                .iter()
                .any(|site| { site.config_path == config && site.name == "Portal" })
        );
    }
}

#[test]
fn scan_supports_both_inspect_app_host_json_shapes() {
    let mock = MockHost::install().with_capabilities(&["project.read", "process:netfxdbg"]);
    mock.set_project_root(Some(ROOT));
    mock.add_file("/Work/.vs/Unrelated/config/applicationhost.config", SITE);
    let project = mock.invocation().project().unwrap();
    let site = json!({"name":"Portal", "physicalPath":WEB, "bindings":[{"protocol":"http", "bindingInformation":"*:8123:"},null]});
    let mut flat = site.clone();
    flat["configPath"] = json!(CONFIG);
    for data in [json!({"configPath":CONFIG,"sites":[site]}), json!([flat])] {
        mock.on_process("netfxdbg", move |args, _| {
            assert_eq!(args, ["inspect-app-host", "--project-root", ROOT]);
            Ok(netfx_success(&data.to_string()))
        });
        let scan = scanner::scan_workspace(&project);
        assert_eq!(scan.sites[0].config_path, CONFIG);
        assert_eq!(scan.sites[0].bindings[0].port, Some(8123));
    }
}

#[test]
fn cancelled_scan_preserves_cached_workspace() {
    let mock = workspace();
    let project = mock.invocation().project().unwrap();
    let mut plugin = WebFormsPlugin::default();
    assert_eq!(plugin.scan(&project, false).unwrap().projects.len(), 1);
    let task = host::begin_task("Scanning WebForms projects…", true);
    mock.cancel_tasks();
    assert!(matches!(
        plugin.scan_with_task(&project, true, Some(&task)),
        Err(Error::Cancelled)
    ));
    assert_eq!(plugin.scans[ROOT].projects.len(), 1);
    assert!(mock.tasks().last().unwrap().reports.is_empty());
}

fn prepare(plugin: &mut WebFormsPlugin, mock: &MockHost, snapshot: Value) -> Result<Value, Error> {
    let patch = plugin
        .run_command(
            "prepare-run-config",
            &mock.invocation(),
            Some(&snapshot.to_string()),
        )?
        .unwrap();
    Ok(serde_json::from_str(&patch).unwrap())
}

#[test]
fn directory_run_uses_exact_safe_build_and_launch_args() {
    let mock = workspace();
    mock.on_process("netfxdbg", |args, _| {
        Ok(netfx_success(if args == ["--version"] {
            "netfxdbg 0.4.1"
        } else {
            ""
        }))
    });
    assert_eq!(
        run_config::build_args(PROJECT, "safe", "Debug", ""),
        [
            "build",
            "--project",
            PROJECT,
            "--mode",
            "safe",
            "--config",
            "Debug"
        ]
    );
    let patch = prepare(
        &mut WebFormsPlugin::default(),
        &mock,
        json!({"mode":"run","params":{"projectPath":PROJECT,"startPath":"Home.aspx?q=1"}}),
    )
    .unwrap();
    assert_eq!(
        patch["args"],
        json!([
            "run",
            "--bitness",
            "x64",
            "--path",
            WEB,
            "--port",
            "8080",
            "--clr",
            "v4.0",
            "--browser-url",
            "http://localhost:8080/Home.aspx?q=1"
        ])
    );
    assert_eq!(patch["command"], "netfxdbg");
    assert_eq!(patch["debugAdapter"], "netfxdbg");
    assert_eq!(patch["cwd"], WEB);
    assert_eq!(
        patch["params"]["launchUrl"],
        "http://localhost:8080/Home.aspx?q=1"
    );
    assert!(mock.output()["WebForms"].contains("started: netfxdbg\n"));
    let tasks = mock.tasks();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Preparing IIS Express launch…");
    assert!(tasks[0].ended);
    assert!(
        tasks[0]
            .reports
            .iter()
            .any(|report| report.2.as_deref() == Some("Finding solutions…"))
    );
    assert!(
        tasks[0]
            .reports
            .last()
            .unwrap()
            .2
            .as_deref()
            .unwrap()
            .contains("safe, Debug")
    );
}

#[test]
fn browser_launch_argument_respects_the_checkbox_and_debugger_version() {
    let mock = workspace();
    mock.set_locale("zh-CN");
    let url = "http://localhost:8080/Default.aspx";
    for (version, mode, enabled, expected) in [
        ((0, 4, 1), "run", true, true),
        ((0, 4, 1), "debug", true, true),
        ((0, 4, 1), "run", false, false),
        ((0, 4, 1), "debug", false, false),
        ((0, 4, 0), "debug", true, false),
    ] {
        let mut plugin = WebFormsPlugin {
            debugger_version: Some(version),
            ..Default::default()
        };
        let patch = prepare(&mut plugin, &mock, json!({"id":"profile","mode":mode,"params":{
            "projectPath":PROJECT,"buildMode":"none","startPath":"/Default.aspx","openBrowser":enabled
        }})).unwrap();
        let args = patch["args"].as_array().unwrap();
        assert_eq!(
            args.windows(2).any(|pair| pair == ["--browser-url", url]),
            expected
        );
        assert_eq!(patch["params"]["launchUrl"], url);
        if expected {
            plugin.handle_events(
                &[Event::Other {
                    kind: "run-started".into(),
                    data: json!({"id":"process","config":"profile","debug":mode == "debug"})
                        .to_string(),
                }],
                &mock.invocation(),
            );
            assert!(mock.opened_urls().is_empty());
        }
    }
    assert!(
        mock.notifications()
            .last()
            .unwrap()
            .body
            .contains("调试时自动打开浏览器需要 netfxdbg 0.4.1")
    );
}

#[test]
fn explicit_iis_output_encoding_requires_a_compatible_debugger() {
    let mock = workspace();
    mock.set_locale("zh-CN");
    for mode in ["run", "debug"] {
        let mut plugin = WebFormsPlugin {
            debugger_version: Some((0, 4, 2)),
            ..Default::default()
        };
        let patch = prepare(&mut plugin, &mock, json!({"mode":mode,"params":{
            "projectPath":PROJECT,"buildMode":"none","outputEncoding":"gbk"
        }})).unwrap();
        assert!(patch["args"].as_array().unwrap().windows(2).any(|pair| pair == ["--output-encoding", "gbk"]));
        assert_eq!(patch["params"]["outputEncoding"], "gbk");
    }

    let mut plugin = WebFormsPlugin {
        debugger_version: Some((0, 4, 1)),
        ..Default::default()
    };
    let old = prepare(&mut plugin, &mock, json!({"mode":"debug","params":{
        "projectPath":PROJECT,"buildMode":"none","outputEncoding":"gbk"
    }})).unwrap_err();
    assert!(old.to_string().contains("netfxdbg 0.4.2"));
    let invalid = prepare(&mut plugin, &mock, json!({"params":{
        "projectPath":PROJECT,"buildMode":"none","outputEncoding":"invalid"
    }})).unwrap_err();
    assert!(invalid.to_string().contains("默认、GBK 或 UTF-8"));
}

#[test]
fn app_host_debug_full_build_uses_override_and_warns_on_stale_path() {
    let mock = workspace();
    mock.on_process("netfxdbg", |args, _| {
        Ok(netfx_success(if args == ["--version"] {
            "netfxdbg 0.4.1"
        } else {
            ""
        }))
    });
    let msbuild = "C:/Program Files/MSBuild.exe";
    assert_eq!(
        run_config::build_args(PROJECT, "full", "Release", msbuild),
        [
            "build",
            "--project",
            PROJECT,
            "--mode",
            "full",
            "--config",
            "Release",
            "--msbuild",
            msbuild
        ]
    );
    let patch = prepare(&mut WebFormsPlugin::default(), &mock, json!({"mode":"debug","params":{
        "projectPath":PROJECT,"launchMode":"applicationhost","appHostConfig":CONFIG,"siteName":"Portal",
        "bitness":"x86","buildMode":"full","configuration":"Release","msbuildPath":msbuild
    }})).unwrap();
    assert_eq!(
        patch["args"],
        json!([
            "run",
            "--bitness",
            "x86",
            "--config",
            CONFIG,
            "--site",
            "Portal",
            "--clr",
            "v4.0",
            "--browser-url",
            "http://localhost:8080/"
        ])
    );
    assert_eq!(patch["params"]["launchUrl"], "http://localhost:8080/");
    assert!(
        mock.notifications()
            .iter()
            .any(|notice| notice.title == "IIS Express physical path")
    );
}

#[test]
fn skip_build_works_without_project_and_rejects_invalid_port_or_site() {
    let mock = MockHost::install().with_capabilities(&["project.read", "process:netfxdbg"]);
    mock.set_project_root(None);
    mock.on_process("netfxdbg", |args, _| {
        assert_eq!(args, ["--version"]);
        Ok(netfx_success("netfxdbg 0.4.0"))
    });
    let mut plugin = WebFormsPlugin::default();
    let result = prepare(
        &mut plugin,
        &mock,
        json!({"params":{"webDir":WEB,"port":65535,"buildMode":"none"}}),
    )
    .unwrap();
    assert_eq!(
        result["args"],
        json!([
            "run",
            "--bitness",
            "x86",
            "--path",
            WEB,
            "--port",
            "65535",
            "--clr",
            "v4.0"
        ])
    );
    assert_eq!(mock.process_runs().len(), 1);
    for port in [0, 65536] {
        assert!(
            prepare(
                &mut plugin,
                &mock,
                json!({"params":{"webDir":WEB,"port":port,"buildMode":"none"}})
            )
            .is_err()
        );
    }
    assert!(prepare(&mut plugin, &mock, json!({"params":{"launchMode":"applicationhost","appHostConfig":CONFIG,"buildMode":"none"}})).is_err());
}

#[test]
fn streaming_build_reports_every_chunk_and_reveals_output_on_failure() {
    let mock = workspace();
    let task = host::begin_task("Streaming build", true);
    let long_line = "编".repeat(150);
    let mut chunks = [
        host::Chunk {
            stdout: format!("Compiling\n {long_line}  \n\n"),
            ..Default::default()
        },
        host::Chunk::default(),
        host::Chunk {
            stdout: "Linking\n".into(),
            stderr: "warning CS0168\n".into(),
            status: None,
        },
        host::Chunk {
            stderr: "error MSB1009\n".into(),
            status: Some(5),
            ..Default::default()
        },
    ]
    .into_iter();
    let status = run_config::stream_build_process(
        &task,
        "Building",
        |timeout| {
            assert_eq!(timeout, 250);
            Ok(chunks.next().expect("wait after process exit"))
        },
        || panic!("kill after process exit"),
    )
    .unwrap();
    assert_eq!(status, Some(5));
    assert!(chunks.next().is_none());
    let truncated = "编".repeat(120);
    let tasks = mock.tasks();
    let reports: Vec<_> = tasks[0]
        .reports
        .iter()
        .map(|(step, total, message)| (*step, *total, message.as_deref().unwrap()))
        .collect();
    assert_eq!(
        reports,
        [
            (0, None, "Building"),
            (1, None, truncated.as_str()),
            (2, None, truncated.as_str()),
            (3, None, "Linking"),
        ]
    );
    assert_eq!(
        mock.output()["WebForms"],
        format!("Compiling\n {long_line}  \n\nLinking\nwarning CS0168\nerror MSB1009\n")
    );
    let mut revealed = false;
    assert!(matches!(run_config::finish_build(status, |channel| {
        assert_eq!(channel, "WebForms");
        revealed = true;
        host::output_reveal(channel)
    }), Err(Error::Failed(message)) if message.contains("exit 5")));
    assert!(revealed);
}

#[test]
fn streaming_build_kills_child_when_task_is_cancelled() {
    let mock = workspace();
    let task = host::begin_task("Streaming build", true);
    let mut waits = 0;
    let mut kills = 0;
    let result = run_config::stream_build_process(
        &task,
        "Building",
        |_| {
            waits += 1;
            mock.cancel_tasks();
            Ok(host::Chunk::default())
        },
        || {
            kills += 1;
            Ok(())
        },
    );
    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!((waits, kills), (1, 1));
    assert_eq!(mock.output()["WebForms"], "Build cancelled.\n");
}

#[test]
fn streaming_build_kills_child_when_wait_fails() {
    let _mock = workspace();
    let task = host::begin_task("Streaming build", true);
    for wait_error in [Error::Cancelled, Error::Failed("wait failed".into())] {
        let expected = wait_error.to_string();
        let mut wait_error = Some(wait_error);
        let mut kills = 0;
        let result = run_config::stream_build_process(
            &task,
            "Building",
            |_| Err(wait_error.take().unwrap()),
            || {
                kills += 1;
                Err(Error::Failed("kill failed".into()))
            },
        );
        assert_eq!(result.unwrap_err().to_string(), expected);
        assert_eq!(kills, 1);
    }
}

#[test]
fn standalone_build_opens_and_ends_its_own_task() {
    let mock = workspace();
    let project = mock.invocation().project().unwrap();
    run_config::build(
        &mut WebFormsPlugin::default(),
        Some(&project),
        PROJECT,
        "safe",
        "Debug",
        "",
        None,
        None,
    )
    .unwrap();
    assert!(mock.output()["WebForms"].contains("started: netfxdbg\n"));
    let tasks = mock.tasks();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Building Portal.csproj…");
    assert!(tasks[0].ended);
    assert_eq!(tasks[0].reports.len(), 1);
}

#[test]
fn repeated_scans_leave_saved_configurations_to_the_native_editor() {
    let mock = workspace();
    mock.add_file("/Work/.vs/Unrelated/config/applicationhost.config", SITE);
    let mut plugin = WebFormsPlugin::default();
    for _ in 0..2 {
        plugin
            .run_command("scan-and-add-configs", &mock.invocation(), None)
            .unwrap();
    }
    let tasks = mock.tasks();
    assert_eq!(tasks.len(), 2);
    for task in tasks {
        assert_eq!(task.title, "Scanning WebForms projects…");
        assert!(task.ended);
    }
    assert_eq!(plugin.scans[ROOT].sites.len(), 1);
    assert_eq!(plugin.scans[ROOT].sites[0].config_path, CONFIG);
    assert!(mock.process_runs().is_empty());
    assert_eq!(
        mock.status_items()["webforms-status"].text,
        "WebForms 1 · IIS 0"
    );
    assert!(mock.saved_run_configs().is_empty());
}

#[test]
fn code_behind_cycles_case_insensitively_and_skips_missing_files() {
    use webforms_lang::next_code_behind_target;
    let base = r"C:\Web\Foo.ASPX";
    let code = format!("{base}.cs");
    let designer = format!("{base}.designer.cs");
    let exists = |path: &str| {
        [base, &code, &designer]
            .iter()
            .any(|file| file.eq_ignore_ascii_case(path))
    };
    assert_eq!(
        next_code_behind_target(base, exists).as_deref(),
        Some(code.as_str())
    );
    assert_eq!(
        next_code_behind_target(&format!("{base}.CS"), exists).as_deref(),
        Some(designer.as_str())
    );
    assert_eq!(
        next_code_behind_target(&designer, exists).as_deref(),
        Some(base)
    );
    assert_eq!(
        next_code_behind_target(&code, |path| path == base).as_deref(),
        Some(base)
    );
    assert_eq!(
        next_code_behind_target("Pages/Nav.ASCX.Designer.VB", |path| path
            == "Pages/Nav.ASCX")
        .as_deref(),
        Some("Pages/Nav.ASCX")
    );
}

#[test]
fn highlights_are_non_overlapping_utf8_byte_ranges() {
    let source = "中文 <%@ Page Language=\"C#\" %>\n<%--注释--%><!--html-->\n<div class='区'><asp:GridView ID=\"gv1\" RUNAT=\"Server\" /><%# new string('字', 2) %></div>";
    let tokens = webforms_lang::highlight_webforms(source);
    assert!(
        tokens
            .windows(2)
            .all(|pair| pair[0].range.end <= pair[1].range.start)
    );
    let has = |word: &str, kind| {
        tokens
            .iter()
            .any(|token| token.kind == kind && &source[token.range.clone()] == word)
    };
    for (word, kind) in [
        ("<%@", Highlight::Macro),
        ("Page", Highlight::Keyword),
        ("Language", Highlight::Attribute),
        ("<%--注释--%>", Highlight::Comment),
        ("<!--html-->", Highlight::Comment),
        ("asp:GridView", Highlight::Type),
        ("RUNAT", Highlight::Keyword),
        ("\"Server\"", Highlight::StringSpecial),
        ("div", Highlight::Tag),
        ("'字'", Highlight::String),
        ("new", Highlight::Keyword),
        ("2", Highlight::Number),
    ] {
        assert!(has(word, kind), "{word}: {kind:?}");
    }
}

#[test]
fn outline_and_folding_cover_controls_script_and_comments() {
    let source = "<%@ Page %><%@ Register %>\n<%--\ncomment\n--%>\n<div>\n<asp:Button\n ID='btnSave' />\n<script runat='server'>\n</script>\n</div>";
    let names: Vec<_> = webforms_lang::outline_webforms(source)
        .into_iter()
        .map(|symbol| symbol.name)
        .collect();
    assert_eq!(
        names,
        [
            "@Page",
            "@Register",
            "asp:Button#btnSave",
            "script runat=server"
        ]
    );
    let folds: Vec<_> = webforms_lang::folding_webforms(source)
        .into_iter()
        .map(|fold| (fold.start_line, fold.end_line, fold.kind))
        .collect();
    assert_eq!(
        folds,
        [
            (1, 3, FoldKind::Comment),
            (4, 9, FoldKind::Region),
            (5, 6, FoldKind::Region),
            (7, 8, FoldKind::Region)
        ]
    );
}

fn node(label: &str, kind: NodeKind) -> NativeNode {
    NativeNode {
        id: label.into(),
        path: format!("{WEB}/{label}"),
        label: label.into(),
        kind,
    }
}

#[test]
fn tree_groups_webforms_and_configs_without_duplicates() {
    let parent = node("Portal", NodeKind::Directory);
    let children = [
        node("Default.aspx.cs", NodeKind::File),
        node("Styles", NodeKind::Directory),
        node("Default.aspx", NodeKind::File),
        node("Default.aspx.Designer.cs", NodeKind::File),
        node("Web.config", NodeKind::File),
        node("Web.Debug.config", NodeKind::File),
    ];
    let result = project_view::group_webforms_children(&parent, &children, true).unwrap();
    assert_eq!(result[0].id, "Styles");
    assert_eq!(result[1].id, "wf:default.aspx");
    assert_eq!(result[5].id, "wf:web.config");
    assert_eq!(
        result[2..5]
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        [
            "Default.aspx",
            "Default.aspx.cs",
            "Default.aspx.Designer.cs"
        ]
    );
    for child in &children {
        assert_eq!(
            result
                .iter()
                .filter(|entry| entry.kind == ProjectionKind::ExistingNode && entry.id == child.id)
                .count(),
            1
        );
    }
    for entry in &result {
        if let Some(parent) = &entry.parent {
            assert!(result.iter().any(|candidate| candidate.id == *parent));
        }
    }
}

#[test]
fn tree_returns_native_view_for_unrelated_empty_or_disabled_inputs() {
    let parent = node("Portal", NodeKind::Directory);
    assert!(project_view::group_webforms_children(&parent, &[], true).is_none());
    assert!(
        project_view::group_webforms_children(&parent, &[node("Web.config", NodeKind::File)], true)
            .is_none()
    );
    assert!(
        project_view::group_webforms_children(
            &parent,
            &[
                node("Web.config", NodeKind::File),
                node("Web.Debug.config", NodeKind::File)
            ],
            false
        )
        .is_none()
    );
}

#[test]
fn opening_a_site_lazily_scans_a_fresh_plugin() {
    let mock = workspace();
    let ctx = mock.invocation();
    let key = format!("site:{CONFIG}|Portal");
    let mut command_plugin = WebFormsPlugin::default();
    assert!(command_plugin.scans.is_empty());
    command_plugin
        .run_command("open-console-url", &ctx, Some(&key))
        .unwrap();
    assert_eq!(command_plugin.scans[ROOT].sites[0].name, "Portal");
    assert_eq!(mock.opened_urls(), ["http://localhost:8080"]);

    let mut services_plugin = WebFormsPlugin::default();
    services_plugin
        .handle(services::SERVICES, ViewEvent::Activate(key), &ctx)
        .unwrap();
    assert_eq!(services_plugin.scans[ROOT].sites[0].name, "Portal");
    assert_eq!(
        mock.opened_urls(),
        ["http://localhost:8080", "http://localhost:8080"]
    );
}

#[test]
fn console_link_opens_json_payload_and_rejects_other_schemes() {
    let mock = MockHost::install();
    mock.on_own_command("open-console-url", |_| Ok(None));
    let mut plugin = WebFormsPlugin::default();
    plugin
        .activate(&mock.context("kylinyz.netfx-webforms"))
        .unwrap();
    plugin
        .run_command(
            "open-console-url",
            &mock.invocation(),
            Some(r#"{"text":"https://localhost:44300/Home.aspx"}"#),
        )
        .unwrap();
    assert_eq!(mock.opened_urls(), ["https://localhost:44300/Home.aspx"]);
    assert!(
        plugin
            .run_command(
                "open-console-url",
                &mock.invocation(),
                Some("file:///C:/Windows")
            )
            .is_err()
    );
}

#[test]
fn activation_registers_all_console_links_and_highlights() {
    let mock = MockHost::install();
    mock.on_own_command("open-console-url", |_| Ok(None));
    WebFormsPlugin::default()
        .activate(&mock.context("kylinyz.netfx-webforms"))
        .unwrap();

    let links = mock.console_links();
    assert_eq!(links.len(), 6);
    for (rule, origin) in links.iter().zip([
        "http://localhost",
        "https://localhost",
        r"http://127\.0\.0\.1",
        r"https://127\.0\.0\.1",
        r"http://\[::1\]",
        r"https://\[::1\]",
    ]) {
        assert_eq!(rule.pattern, format!(r#"{origin}:[0-9]+(?:/[^\s<>"']*)?"#));
        assert!(!rule.pattern.contains("https?") && !rule.pattern.contains('|'));
        assert_eq!(rule.command, "open-console-url");
        assert_eq!(rule.tooltip.as_deref(), Some("Open local site"));
        assert_eq!(rule.foreground.as_deref(), Some("bright-blue"));
        assert_eq!(rule.styles, ["underline"]);
        assert!(rule.enabled && rule.ignore_case);
    }

    let highlights = mock.console_rules();
    assert_eq!(highlights.len(), 4);
    for (rule, (pattern, color)) in highlights.iter().zip([
        (r"\berror\s+CS[0-9]+\b", "red"),
        (r"\berror\s+MSB[0-9]+\b", "red"),
        (r"\bwarning\s+CS[0-9]+\b", "yellow"),
        (r"\bwarning\s+MSB[0-9]+\b", "yellow"),
    ]) {
        assert_eq!(rule.pattern, pattern);
        assert_eq!(rule.foreground.as_deref(), Some(color));
        assert!(rule.enabled && rule.ignore_case && !rule.whole_line);
    }
}

#[test]
fn health_check_refreshes_environment_and_prepares_workspace_markdown() {
    let mock = workspace();
    mock.add_file(
        "/Work/Portal.sln",
        r#"Project("{OLD}") = "Portal", "Portal/Portal.csproj", "{ID}""#,
    );
    mock.on_process("netfxdbg", |args, _| match args[0].as_str() {
        "--version" => Ok(netfx_success("netfxdbg 0.4.0")),
        "env" => {
            assert_eq!(args, ["env", "--json"]);
            Ok(netfx_success(r#"{
                "msbuilds":[{"displayName":"Visual Studio Build Tools","version":"17.14","path":"C:/VS/MSBuild.exe","hasWebTargets":true}],
                "iisExpress":{"x86":"C:/IIS/x86/iisexpress.exe","x64":null},
                "frameworks":["v4.6","v4.8"]
            }"#))
        }
        "inspect-app-host" => Ok(netfx_success("[]")),
        _ => panic!("unexpected arguments: {args:?}"),
    });
    let mut plugin = WebFormsPlugin::default();
    let ctx = mock.invocation();
    plugin
        .environments
        .insert(ROOT.into(), json!({"stale": true}));
    plugin.run_command("health-check", &ctx, None).unwrap();

    let env = &plugin.environments[ROOT];
    let (tab, summary) = services::health_report(env, plugin.scans.get(ROOT));
    assert_eq!(tab.title, "WebForms Health Check");
    assert_eq!(tab.file_name.as_deref(), Some("webforms-health.md"));
    assert_eq!(tab.language.as_deref(), Some("markdown"));
    assert!(tab.read_only && tab.actions.is_empty());
    for text in [
        "## Visual Studio MSBuild",
        "Visual Studio Build Tools · 17.14 · C:/VS/MSBuild.exe",
        "## IIS Express",
        "**x86** — C:/IIS/x86/iisexpress.exe",
        "**x64** — Executable not detected",
        "## .NET Framework 4.x Reference Assemblies",
        "**v4.5** — Not detected",
        "**v4.8** — Detected",
        "## Roslyn Language Server & `.sln` Readiness",
        "`roslyn-language-server`",
        "`BuildHost-net472`",
        "/Work/Portal.sln",
        "## Workspace WebForms Audit",
        "**Portal** — v4.8, x64",
        "BeforeBuild can modify Web.config",
        "applicationhost.config",
        r"C:\Old\Portal",
    ] {
        assert!(
            tab.content.contains(text),
            "missing {text:?} in {}",
            tab.content
        );
    }
    assert_eq!(mock.output()["WebForms"], summary);
    let messages = mock.view_messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].0, services::PANEL);
    assert_eq!(
        serde_json::from_str::<Value>(&messages[0].1).unwrap(),
        json!({"type":"panel-state","env":env})
    );

    plugin
        .handle(
            services::PANEL,
            ViewEvent::Message(json!({"type":"health-check"}).to_string()),
            &ctx,
        )
        .unwrap();
    assert_eq!(mock.output()["WebForms"], summary.repeat(2));
    assert_eq!(
        mock.view_messages(),
        [messages[0].clone(), messages[0].clone()]
    );
    assert_eq!(
        mock.process_runs()
            .iter()
            .filter(|run| run.args == ["--version"])
            .count(),
        1
    );
}

#[test]
fn attach_command_starts_debug_and_panel_warns_for_elevated_process() {
    let mock = workspace();
    mock.on_process("netfxdbg", |args, _| {
        if args == ["--version"] { return Ok(netfx_success("netfxdbg 0.4.0")); }
        assert_eq!(args, ["ps", "--json"]);
        Ok(netfx_success(r#"[
            {"pid":1234,"name":"iisexpress.exe","bitness":"x86","site":"Portal","commandLine":"iisexpress.exe /site:Portal"},
            {"pid":5678,"name":"w3wp.exe","bitness":"x64","site":"Intranet","appPool":"WebPool","isElevatedRequired":true,"commandLine":"w3wp.exe -ap WebPool"}
        ]"#))
    });
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();
    let configs = plugin.execution_configurations(ROOT);
    assert_eq!(configs.len(), 1);
    assert_eq!(
        configs[0].launch.config,
        PluginRunConfiguration {
            id: "netfx-attach".into(),
            name: "Attach to .NET Framework Process".into(),
            program: "netfxdbg".into(),
            args: vec!["attach".into()],
            ..Default::default()
        }
    );
    assert!(configs[0].launch.env.is_empty());
    assert_eq!(
        configs[0].launch.debugger,
        Some(Debugger::Launch {
            language: "webforms".into()
        })
    );
    assert_eq!(configs[0].output_mode, OutputMode::Pipes);
    mock.set_execution_configurations(configs);
    mock.answer_next_prompt(Some(&["1234"]));
    plugin.run_command("attach-process", &ctx, None).unwrap();
    plugin
        .handle(
            services::PANEL,
            ViewEvent::Message(json!({"type":"attach-pid","pid":5678}).to_string()),
            &ctx,
        )
        .unwrap();

    let notices = mock.notifications();
    assert_eq!(notices.len(), 2);
    assert_eq!(notices[0].level, NotificationLevel::Info);
    assert_eq!(
        notices[0].body,
        "Attaching netfxdbg debugger to iisexpress.exe (PID 1234, x86)…"
    );
    assert_eq!(notices[1].level, NotificationLevel::Warning);
    assert!(
        notices[1]
            .body
            .contains("Restart OpenIDEA as Administrator")
    );
    assert!(notices[1].body.contains("PID 5678, AppPool WebPool"));
    let runs = mock.configuration_runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].1, "netfx-attach");
    assert_eq!(runs[0].2, ["--pid", "1234"]);
    assert!(runs[0].3);
    assert!(mock.saved_run_configs().is_empty());
    let output = mock.output();
    for text in [
        "w3wp.exe (PID 5678, AppPool WebPool)",
        "Bitness: x64\nSite: Intranet",
        "Command line: w3wp.exe -ap WebPool",
    ] {
        assert!(output["WebForms"].contains(text));
    }
    let messages = mock.view_messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&messages[0].1).unwrap(),
        json!({"type":"panel-result","action":"attach-pid","ok":true,"pid":5678})
    );
}

#[test]
fn attach_fallback_upserts_saved_config_and_prepares_without_build() {
    let mock = workspace();
    mock.on_process("netfxdbg", |args, _| {
        if args == ["--version"] {
            return Ok(netfx_success("netfxdbg 0.4.0"));
        }
        assert_eq!(args, ["ps", "--json"]);
        Ok(netfx_success(
            r#"[{"pid":1234,"name":"iisexpress.exe","bitness":"x86"}]"#,
        ))
    });
    let mut plugin = WebFormsPlugin::default();
    for _ in 0..2 {
        plugin
            .run_command("attach-process", &mock.invocation(), Some("1234"))
            .unwrap();
    }
    assert!(mock.configuration_runs().is_empty());
    let configs = mock.saved_run_configs();
    assert_eq!(configs.len(), 1);
    let (id, draft) = configs.first_key_value().unwrap();
    assert_eq!(draft.type_id, "iis-express");
    assert_eq!(draft.name, "Attach PID 1234 (iisexpress.exe)");
    assert_eq!(draft.command.as_deref(), Some("netfxdbg"));
    assert_eq!(draft.args, ["attach", "--pid", "1234"]);
    let params: BTreeMap<_, _> = draft.params.iter().cloned().collect();
    assert_eq!(
        json!(params),
        json!({"launchMode":"attach","attachPid":"1234","buildMode":"none"})
    );
    assert_eq!(
        mock.opened_edit_configurations(),
        [Some(id.clone()), Some(id.clone())]
    );
    assert!(
        mock.notifications()
            .last()
            .unwrap()
            .body
            .contains("Click Debug")
    );
    let prepared = prepare(
        &mut plugin,
        &mock,
        json!({"mode":"debug","params":{
        "launchMode":"attach","attachPid":1234,"buildMode":"full"}}),
    )
    .unwrap();
    assert_eq!(
        prepared,
        json!({"command":"netfxdbg","args":["attach","--pid","1234"],"debugAdapter":"netfxdbg",
        "params":{"launchMode":"attach","attachPid":"1234","buildMode":"none"}})
    );
    assert!(
        prepare(
            &mut plugin,
            &mock,
            json!({"params":{"launchMode":"attach","attachPid":0}})
        )
        .is_err()
    );
    assert_eq!(mock.process_runs().len(), 3);
}

const SOLUTION: &str = "/Work/Portal/Portal.sln";

fn solution_nodes(
    plugin: &mut WebFormsPlugin,
    ctx: &Invocation,
) -> Vec<openidea_plugin::views::TreeItem> {
    let Body::Tree(nodes) = plugin.render(solution_view::ID, None, ctx).unwrap().body else {
        panic!("expected a solution tree");
    };
    let mut seen = BTreeSet::new();
    for node in &nodes {
        assert!(
            node.parent
                .as_ref()
                .is_none_or(|parent| seen.contains(parent))
        );
        assert!(seen.insert(node.key.clone()), "duplicate key: {}", node.key);
    }
    nodes
}

#[test]
fn opens_the_solution_explorer_once_and_reuses_discovery_until_entries_change() {
    let mock = workspace();
    let sln = r#"Project("{TYPE}") = "Web app", "Portal.csproj", "{ID}""#;
    mock.add_file(SOLUTION, sln);
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();
    let expanded = Event::Other {
        kind: "project-tree-expanded".into(),
        data: json!([ROOT]).to_string(),
    };
    plugin.handle_events(std::slice::from_ref(&expanded), &ctx);
    assert_eq!(mock.revealed_views(), [solution_view::ID]);
    let nodes = solution_nodes(&mut plugin, &ctx);
    assert_eq!(nodes.len(), 2);
    assert!(nodes[0].expanded);
    assert_eq!(nodes[1].label, "Web app");
    assert!(!nodes[1].expanded);

    let other = "/Work/Portal/Other.sln";
    mock.add_file(other, sln);
    plugin.handle_events(std::slice::from_ref(&expanded), &ctx);
    assert_eq!(mock.revealed_views(), [solution_view::ID]);
    assert_eq!(solution_nodes(&mut plugin, &ctx), nodes);

    plugin.handle_events(
        &[Event::FilesChanged(openidea_plugin::FilesChanged {
            project: Some(ROOT.into()),
            created: vec![other.into()],
            ..Default::default()
        })],
        &ctx,
    );
    let Body::List(candidates) = plugin.render(solution_view::ID, None, &ctx).unwrap().body else {
        panic!("expected a solution candidate list");
    };
    assert_eq!(candidates.len(), 2);
    let candidate = candidates
        .iter()
        .find(|item| item.label == "Other.sln")
        .unwrap();
    // The list displayed by the host can outlive the instance that rendered it.
    let mut plugin = WebFormsPlugin::default();
    plugin
        .handle(
            solution_view::ID,
            ViewEvent::Select(candidate.key.clone()),
            &ctx,
        )
        .unwrap();
    assert_eq!(host::storage::get(&dotnet_entry_key(ROOT)).unwrap(), None);
    plugin
        .handle(
            solution_view::ID,
            ViewEvent::Activate(candidate.key.clone()),
            &ctx,
        )
        .unwrap();
    assert_eq!(
        host::storage::get(&dotnet_entry_key(ROOT)).unwrap().as_deref(),
        Some(other)
    );
    assert_eq!(mock.refreshed_views().last().unwrap(), solution_view::ID);
    assert_eq!(solution_nodes(&mut plugin, &ctx)[0].label, "Other.sln");

    let reveal_count = mock.revealed_views().len();
    mock.set_project_root(None);
    plugin.handle_events(&[Event::ProjectClosed(ROOT.into())], &ctx);
    mock.set_project_root(Some(ROOT));
    plugin.handle_events(&[expanded], &ctx);
    assert_eq!(mock.revealed_views().len(), reveal_count + 1);
    let nodes = solution_nodes(&mut plugin, &ctx);
    assert_eq!(nodes[0].label, "Other.sln");
    assert_eq!(nodes[1].label, "Web app");
    assert!(plugin.scans.is_empty());
    assert!(mock.process_runs().is_empty());
}

#[test]
fn automatic_solution_explorer_skips_plain_folders_and_falls_back_from_missing_selection() {
    let mock = MockHost::install().with_capabilities(&["project.read", "storage"]);
    mock.add_file("/Work/README.md", "");
    mock.set_project_root(Some(ROOT));
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();
    let expanded = Event::Other {
        kind: "project-tree-expanded".into(),
        data: json!([ROOT]).to_string(),
    };
    plugin.handle_events(std::slice::from_ref(&expanded), &ctx);
    assert!(mock.revealed_views().is_empty());
    mock.add_file(PROJECT, CSPROJ);
    plugin.handle_events(std::slice::from_ref(&expanded), &ctx);
    assert!(mock.revealed_views().is_empty());

    host::storage::set(&dotnet_entry_key(ROOT), SOLUTION).unwrap();
    plugin.handle_events(&[Event::ProjectClosed(ROOT.into()), expanded], &ctx);
    assert_eq!(mock.revealed_views(), [solution_view::ID]);
    let nodes = solution_nodes(&mut plugin, &ctx);
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].label, scanner::basename(PROJECT));
    assert!(mock.process_runs().is_empty());
}

fn expand_solution_path(
    plugin: &mut WebFormsPlugin,
    ctx: &Invocation,
    parent: &str,
    labels: &[&str],
) -> String {
    let mut parent = parent.to_owned();
    for label in labels {
        let nodes = solution_nodes(plugin, ctx);
        let node = nodes
            .iter()
            .find(|node| node.label == *label && node.parent.as_deref() == Some(&parent))
            .unwrap_or_else(|| panic!("missing {label} below {parent}"));
        parent = node.key.clone();
        plugin
            .handle(solution_view::ID, ViewEvent::Expand(parent.clone()), ctx)
            .unwrap();
    }
    parent
}

#[test]
fn solution_explorer_applies_first_toggle_after_plugin_reclaim() {
    let mock = MockHost::install().with_capabilities(&["project.read", "storage"]);
    mock.set_project_root(Some(ROOT));
    mock.add_file(
        SOLUTION,
        r#"Project("{TYPE}") = "Portal", "Portal.csproj", "{ID}""#,
    );
    mock.add_file(
        PROJECT,
        r#"<Project><ItemGroup><Compile Include="Pages\Home.cs" /><Compile Include="Api\Handler.cs" /></ItemGroup></Project>"#,
    );
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();
    let solution = solution_nodes(&mut plugin, &ctx)[0].key.clone();
    let pages = expand_solution_path(&mut plugin, &ctx, &solution, &["Portal", "Pages"]);
    let api = solution_nodes(&mut plugin, &ctx)
        .into_iter()
        .find(|node| node.label == "Api")
        .unwrap()
        .key;

    // The host keeps the rendered tree while reclaiming the plugin instance.
    let mut plugin = WebFormsPlugin::default();
    let refreshes = mock.refreshed_views().len();
    plugin
        .handle(solution_view::ID, ViewEvent::Expand(api), &ctx)
        .unwrap();
    assert_eq!(mock.refreshed_views()[refreshes..], [solution_view::ID]);
    let nodes = solution_nodes(&mut plugin, &ctx);
    assert!(nodes.iter().any(|node| node.label == "Home.cs"));
    assert!(nodes.iter().any(|node| node.label == "Handler.cs"));

    let mut plugin = WebFormsPlugin::default();
    let refreshes = mock.refreshed_views().len();
    plugin
        .handle(solution_view::ID, ViewEvent::Collapse(pages), &ctx)
        .unwrap();
    assert_eq!(mock.refreshed_views()[refreshes..], [solution_view::ID]);
    let nodes = solution_nodes(&mut plugin, &ctx);
    assert!(!nodes.iter().any(|node| node.label == "Home.cs"));
    assert!(nodes.iter().any(|node| node.label == "Handler.cs"));

    plugin
        .handle(solution_view::ID, ViewEvent::Collapse(solution.clone()), &ctx)
        .unwrap();
    let mut plugin = WebFormsPlugin::default();
    let nodes = solution_nodes(&mut plugin, &ctx);
    assert_eq!(nodes.len(), 1);
    assert!(!nodes[0].expanded);

    mock.set_project_root(Some(WEB));
    let nodes = solution_nodes(&mut plugin, &mock.invocation());
    assert_eq!(nodes[0].key, solution);
    assert!(nodes[0].expanded);
}

#[test]
fn solution_explorer_opens_link_targets_through_native_view_events() {
    let mock = MockHost::install()
        .with_capabilities(&["project.read", "editor.read", "process:netfxdbg", "storage"]);
    mock.set_project_root(Some(ROOT));
    mock.on_process("netfxdbg", |args, _| panic!("unexpected process: {args:?}"));
    let sln = include_str!("../tests/fixtures/solution-explorer/Portal/Portal.sln");
    mock.add_file(SOLUTION, sln);
    mock.add_file("/Work/Portal/Other.SLN", sln);
    mock.add_file(
        PROJECT,
        include_str!("../tests/fixtures/solution-explorer/Portal/Portal.csproj"),
    );
    mock.add_file(
        "/Work/Shared/Original.cs",
        include_str!("../tests/fixtures/solution-explorer/Shared/Original.cs"),
    );
    mock.add_file(
        "/Work/Library/Library.csproj",
        include_str!("../tests/fixtures/solution-explorer/Library/Library.csproj"),
    );
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();
    plugin
        .run_command("show-solution-explorer", &ctx, None)
        .unwrap();
    assert_eq!(mock.revealed_views(), [solution_view::ID]);

    let Body::List(candidates) = plugin.render(solution_view::ID, None, &ctx).unwrap().body else {
        panic!("expected a solution candidate list");
    };
    let other_solution = candidates
        .iter()
        .find(|item| item.label == "Other.SLN")
        .unwrap();
    plugin
        .handle(
            solution_view::ID,
            ViewEvent::Activate(other_solution.key.clone()),
            &ctx,
        )
        .unwrap();
    let other_key = solution_nodes(&mut plugin, &ctx)[0].key.clone();
    let other_web =
        expand_solution_path(&mut plugin, &ctx, &other_key, &["Apps", "Nested", "Portal (Web)"]);
    expand_solution_path(&mut plugin, &ctx, &other_web, &["Virtual"]);
    let other_link = solution_nodes(&mut plugin, &ctx)
        .into_iter()
        .find(|node| node.label == "Visible & Renamed.cs")
        .unwrap();
    plugin
        .run_command("open-dotnet-workspace", &ctx, Some(SOLUTION))
        .unwrap();
    let solution_key = solution_nodes(&mut plugin, &ctx)[0].key.clone();
    let web_key =
        expand_solution_path(&mut plugin, &ctx, &solution_key, &["Apps", "Nested", "Portal (Web)"]);
    let updated = solution_nodes(&mut plugin, &ctx);
    let web = updated.iter().find(|node| node.key == web_key).unwrap().clone();
    assert_eq!(
        updated
            .iter()
            .filter(|node| node.label == "Dependencies")
            .count(),
        1
    );
    assert_ne!(web.key, other_web);
    expand_solution_path(&mut plugin, &ctx, &web.key, &["Dependencies", "Project References"]);
    let deps = solution_nodes(&mut plugin, &ctx)
        .into_iter().find(|node| node.label == "Dependencies").unwrap();
    expand_solution_path(&mut plugin, &ctx, &deps.key, &["Assemblies"]);
    expand_solution_path(&mut plugin, &ctx, &deps.key, &["NuGet Packages"]);
    let updated = solution_nodes(&mut plugin, &ctx);
    for label in ["Plain.cs", "Notes.txt", "System.Web", "Example.Package", "Newtonsoft.Json"] {
        assert!(updated.iter().any(|node| node.label == label), "{label}");
    }
    let row = |label: &str| updated.iter().find(|node| node.label == label).unwrap();
    for label in ["Dependencies", "Plain.cs", "Virtual", "Portal.csproj"] {
        assert_eq!(row(label).parent.as_deref(), Some(web.key.as_str()));
    }
    for (label, group) in [
        ("Library", "Project References"),
        ("Newtonsoft.Json", "Assemblies"),
        ("System.Web", "Assemblies"),
        ("Example.Package", "NuGet Packages"),
    ] {
        assert_eq!(row(group).parent.as_deref(), Some(row("Dependencies").key.as_str()));
        let item = updated.iter().find(|node| {
            node.label == label && node.parent.as_deref() == Some(row(group).key.as_str())
        });
        assert!(item.is_some(), "missing {label} in {group}");
    }
    assert_eq!(row("Newtonsoft.Json").detail.as_deref(), Some(r"..\packages\Newtonsoft.Json.13.0.3\lib\net40\Newtonsoft.Json.dll"));
    assert_eq!(row("Example.Package").detail.as_deref(), Some("1.0"));
    for label in ["Wrong.txt", "Generated.cs", "*.cs"] {
        assert!(!updated.iter().any(|node| node.label == label), "{label}");
    }
    let virtual_folder = updated.iter().find(|node| node.label == "Virtual").unwrap();
    plugin
        .handle(
            solution_view::ID,
            ViewEvent::Expand(virtual_folder.key.clone()),
            &ctx,
        )
        .unwrap();
    let updated = solution_nodes(&mut plugin, &ctx);
    assert!(
        updated
            .iter()
            .find(|node| node.key == virtual_folder.key)
            .unwrap()
            .expanded
    );
    let link = updated
        .iter()
        .find(|node| node.label == "Visible & Renamed.cs")
        .unwrap();
    assert_ne!(link.key, other_link.key);
    assert_eq!(link.parent.as_deref(), Some(virtual_folder.key.as_str()));
    assert_eq!(link.detail.as_deref(), Some("Linked file"));
    for (label, target) in [
        ("Visible & Renamed.cs", "/Work/Shared/Original.cs"),
        ("Alias.cs", "/Work/Shared/Original.cs"),
        ("Portal.csproj", PROJECT),
        ("Library", "/Work/Library/Library.csproj"),
    ] {
        let node = updated
            .iter()
            .find(|node| node.label == label && !node.expandable)
            .unwrap();
        plugin
            .handle(
                solution_view::ID,
                ViewEvent::Activate(node.key.clone()),
                &ctx,
            )
            .unwrap();
        assert_eq!(host::open_editors().unwrap()[0].path, target);
    }
    let project = ctx.project().unwrap();
    for (label, expected) in [
        ("Missing.cs", "not found"),
        ("Outside.cs", "outside the project root"),
    ] {
        let node = updated.iter().find(|node| node.label == label).unwrap();
        let error = plugin.solution_views[ROOT]
            .activate(&project, &node.key)
            .unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
        plugin
            .handle(
                solution_view::ID,
                ViewEvent::Activate(node.key.clone()),
                &ctx,
            )
            .unwrap();
        assert_eq!(
            host::open_editors().unwrap()[0].path,
            "/Work/Library/Library.csproj"
        );
    }
    plugin
        .handle(
            solution_view::ID,
            ViewEvent::Collapse(web.key.clone()),
            &ctx,
        )
        .unwrap();
    assert!(
        !solution_nodes(&mut plugin, &ctx)
            .iter()
            .any(|node| node.label == "Dependencies")
    );

    mock.add_file(
        PROJECT,
        r#"<Project><ItemGroup><Compile Include="New.cs" /></ItemGroup></Project>"#,
    );
    plugin
        .handle(solution_view::ID, ViewEvent::Button("refresh".into()), &ctx)
        .unwrap();
    plugin
        .handle(solution_view::ID, ViewEvent::Expand(web.key.clone()), &ctx)
        .unwrap();
    let nodes = solution_nodes(&mut plugin, &ctx);
    assert!(nodes.iter().any(|node| node.label == "New.cs"));
    assert!(!nodes.iter().any(|node| node.label == "Virtual"));
    plugin
        .handle(solution_view::ID, ViewEvent::Collapse(solution_key.clone()), &ctx)
        .unwrap();
    let collapsed = solution_nodes(&mut plugin, &ctx);
    assert!(!collapsed.iter().any(|node| node.key == web.key));
    plugin
        .handle(solution_view::ID, ViewEvent::Expand(solution_key), &ctx)
        .unwrap();
    let reopened = solution_nodes(&mut plugin, &ctx);
    assert!(reopened.iter().any(|node| node.key == web.key));
    assert!(reopened.iter().any(|node| node.label == "New.cs"));
    assert!(
        mock.refreshed_views()
            .iter()
            .all(|view| view == solution_view::ID)
    );
    assert!(mock.process_runs().is_empty());
}

#[test]
fn solution_explorer_uses_short_keys_for_deep_link_paths() {
    let mock = MockHost::install().with_capabilities(&["project.read", "editor.read"]);
    mock.set_project_root(Some(ROOT));
    mock.add_file(
        SOLUTION,
        r#"Project("{TYPE}") = "Portal", "Portal.csproj", "{ID}""#,
    );
    let folders = "LongLogicalFolderName/".repeat(75);
    mock.add_file(
        PROJECT,
        &format!(
            r#"<Project><ItemGroup>
        <Compile Include="../Shared/Original.cs" Link="{folders}Visible.cs" />
    </ItemGroup></Project>"#
        ),
    );
    mock.add_file("/Work/Shared/Original.cs", "// actual shared file");
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();
    let nodes = solution_nodes(&mut plugin, &ctx);
    plugin
        .handle(
            solution_view::ID,
            ViewEvent::Expand(nodes[1].key.clone()),
            &ctx,
        )
        .unwrap();
    let project_key = nodes[1].key.clone();
    expand_solution_path(
        &mut plugin, &ctx, &project_key, &vec!["LongLogicalFolderName"; 75],
    );
    let nodes = solution_nodes(&mut plugin, &ctx);
    assert!(nodes.iter().all(|node| node.key.len() <= 1024));
    let file = nodes
        .iter()
        .find(|node| node.label == "Visible.cs")
        .unwrap();
    plugin
        .handle(
            solution_view::ID,
            ViewEvent::Activate(file.key.clone()),
            &ctx,
        )
        .unwrap();
    assert_eq!(
        host::open_editors().unwrap()[0].path,
        "/Work/Shared/Original.cs"
    );
}

#[test]
fn solution_explorer_handles_empty_missing_and_cyclic_entries() {
    let mock = MockHost::install().with_capabilities(&["project.read"]);
    mock.set_project_root(None);
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();
    let message =
        |plugin: &mut WebFormsPlugin| plugin.render(solution_view::ID, None, &ctx).unwrap().body;
    assert!(
        matches!(message(&mut plugin), Body::Message(text) if text.contains(".sln, .slnx or .csproj"))
    );
    mock.set_project_root(Some(ROOT));
    assert!(matches!(message(&mut plugin), Body::Message(text) if text.contains("No .sln")));
    mock.add_file(
        SOLUTION,
        r#"
Project("{2150E333-8FDC-42A3-9474-1A3956D46DE8}") = "Cycle A", "A", "{A}"
Project("{2150E333-8FDC-42A3-9474-1A3956D46DE8}") = "Cycle B", "B", "{B}"
Project("{TYPE}") = "Missing project", "Missing.csproj", "{C}"
Project("{TYPE}") = "Duplicate", "Missing.csproj", "{c}"
GlobalSection(NestedProjects) = preSolution
    {A} = {B}
    {B} = {A}
    {C} = {Missing}
EndGlobalSection
"#,
    );
    plugin.handle_events(
        &[Event::FilesChanged(openidea_plugin::FilesChanged {
            created: vec![SOLUTION.into()],
            ..Default::default()
        })],
        &ctx,
    );
    let nodes = solution_nodes(&mut plugin, &ctx);
    assert_eq!(nodes.len(), 3);
    let project = nodes
        .iter()
        .find(|node| node.label == "Missing project")
        .unwrap();
    assert_eq!(project.parent.as_deref(), Some(nodes[0].key.as_str()));
    plugin
        .handle(
            solution_view::ID,
            ViewEvent::Expand(project.key.clone()),
            &ctx,
        )
        .unwrap();
    let nodes = solution_nodes(&mut plugin, &ctx);
    assert!(
        nodes
            .iter()
            .any(|node| node.label == "Cannot read project file")
    );

    plugin.handle_events(
        &[Event::FilesChanged(openidea_plugin::FilesChanged {
            modified: vec![SOLUTION.into()],
            ..Default::default()
        })],
        &ctx,
    );
    assert_eq!(mock.refreshed_views().last().unwrap(), solution_view::ID);
}

#[test]
fn open_solution_uses_explicit_selection_workspace_picker_or_native_browser() {
    let mock = workspace();
    mock.add_file(SOLUTION, "");
    let mut plugin = WebFormsPlugin::default();
    let ctx = mock.invocation();
    plugin
        .run_command(
            "open-solution-workspace",
            &ctx,
            Some(r"C:\Examples\Archive.SLN"),
        )
        .unwrap();
    mock.select_paths(&[PROJECT, SOLUTION]);
    plugin
        .run_command("open-solution-workspace", &ctx, Some("ignore.txt"))
        .unwrap();
    mock.select_paths(&[]);
    mock.answer_next_prompt(Some(&[SOLUTION]));
    plugin
        .run_command("open-solution-workspace", &ctx, None)
        .unwrap();
    mock.answer_next_prompt(Some(&["__browse__"]));
    mock.answer_next_prompt(Some(&[r"D:\Sample\Demo.sln"]));
    plugin
        .run_command("open-solution-workspace", &ctx, None)
        .unwrap();
    mock.answer_next_prompt(None);
    assert!(matches!(
        plugin.run_command("open-solution-workspace", &ctx, None),
        Err(Error::Cancelled)
    ));
    mock.answer_next_prompt(Some(&["__browse__"]));
    mock.answer_next_prompt(None);
    assert!(matches!(
        plugin.run_command("open-solution-workspace", &ctx, None),
        Err(Error::Cancelled)
    ));
    assert_eq!(
        mock.opened_projects(),
        [
            ("C:/Examples".into(), true),
            ("D:/Sample".into(), true)
        ]
    );
    assert_eq!(mock.revealed_views(), [solution_view::ID, solution_view::ID]);
    assert_eq!(host::storage::get(&dotnet_entry_key(ROOT)).unwrap().as_deref(), Some(SOLUTION));
}

#[test]
fn open_solution_browses_without_workspace_solutions_and_validates_extension() {
    let mock = workspace();
    let mut plugin = WebFormsPlugin::default();
    let ctx = mock.invocation();
    mock.answer_next_prompt(Some(&["/Sample/Demo.sln"]));
    plugin
        .run_command("open-solution-workspace", &ctx, None)
        .unwrap();
    mock.set_project_root(None);
    mock.answer_next_prompt(Some(&["/Other/Demo.SLN"]));
    plugin
        .run_command("open-solution-workspace", &ctx, None)
        .unwrap();
    mock.answer_next_prompt(Some(&["/Other/Demo.csproj"]));
    assert!(matches!(
        plugin.run_command("open-solution-workspace", &ctx, None),
        Err(Error::Failed(_))
    ));
    assert_eq!(
        mock.opened_projects(),
        [("/Sample".into(), true), ("/Other".into(), true)]
    );
}

#[test]
fn dotnet_entry_keeps_exact_solution_and_restores_it_for_the_workspace() {
    let mock = workspace();
    let other = "/Work/Portal/Other.sln";
    let sln = include_str!("../tests/fixtures/solution-explorer/Portal/Portal.sln");
    mock.add_file(SOLUTION, sln);
    mock.add_file(other, sln);
    mock.on_process("netfxdbg", |args, _| panic!("unexpected process: {args:?}"));
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();

    plugin
        .run_command("open-dotnet-workspace", &ctx, Some(SOLUTION))
        .unwrap();
    let roots = |plugin: &mut WebFormsPlugin| {
        solution_nodes(plugin, &ctx)
            .into_iter()
            .filter(|node| node.parent.is_none())
            .map(|node| node.label)
            .collect::<Vec<_>>()
    };
    assert_eq!(roots(&mut plugin), ["Portal.sln"]);
    plugin
        .run_command("open-dotnet-workspace", &ctx, Some(other))
        .unwrap();
    assert_eq!(roots(&mut plugin), ["Other.sln"]);
    let mut reopened = WebFormsPlugin::default();
    assert_eq!(roots(&mut reopened), ["Other.sln"]);
    assert!(mock.opened_projects().is_empty());
    assert!(mock.process_runs().is_empty());
}

#[test]
fn dotnet_entry_opens_repository_slnx_and_standalone_sdk_project() {
    let mock = workspace();
    mock.set_project_root(None);
    let root = "/Repo/debugger";
    let slnx = "/Repo/debugger/NetFxDbg.slnx";
    let cli = "/Repo/debugger/src/NetFxDbg.Cli/NetFxDbg.Cli.csproj";
    mock.add_file(slnx, include_str!("../../debugger/NetFxDbg.slnx"));
    mock.add_file(
        cli,
        include_str!("../../debugger/src/NetFxDbg.Cli/NetFxDbg.Cli.csproj"),
    );
    mock.on_process("netfxdbg", |args, _| panic!("unexpected process: {args:?}"));
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();

    let view = plugin.render(solution_view::ID, None, &ctx).unwrap();
    assert!(view.toolbar.iter().any(|button| button.id == "open-entry"));
    mock.answer_next_prompt(None);
    plugin
        .handle(solution_view::ID, ViewEvent::Button("open-entry".into()), &ctx)
        .unwrap();
    assert!(mock.opened_projects().is_empty());

    mock.answer_next_prompt(Some(&[slnx]));
    plugin
        .handle(solution_view::ID, ViewEvent::Button("open-entry".into()), &ctx)
        .unwrap();
    assert_eq!(mock.opened_projects(), [(root.into(), true)]);
    mock.set_project_root(Some(root));
    let mut reopened = WebFormsPlugin::default();
    let nodes = solution_nodes(&mut reopened, &ctx);
    assert_eq!(nodes[0].label, "NetFxDbg.slnx");
    assert_eq!(
        nodes
            .iter()
            .filter(|node| node.parent.as_ref() == Some(&nodes[0].key))
            .count(),
        4
    );
    for name in [
        "NetFxDbg.Core",
        "NetFxDbg.Engine",
        "NetFxDbg.Cli",
        "NetFxDbg.Tests",
    ] {
        assert!(nodes.iter().any(|node| node.label == name), "{name}");
    }

    plugin
        .run_command("open-dotnet-workspace", &ctx, Some(cli))
        .unwrap();
    let nodes = solution_nodes(&mut plugin, &ctx);
    let roots: Vec<_> = nodes.iter().filter(|node| node.parent.is_none()).collect();
    assert_eq!(roots.len(), 1);
    assert!(roots[0].label.starts_with("NetFxDbg.Cli"));
    plugin
        .handle(
            solution_view::ID,
            ViewEvent::Expand(roots[0].key.clone()),
            &ctx,
        )
        .unwrap();
    expand_solution_path(&mut plugin, &ctx, &roots[0].key, &["Dependencies", "Project References"]);
    let nodes = solution_nodes(&mut plugin, &ctx);
    assert!(
        nodes
            .iter()
            .any(|node| node.label == "NetFxDbg.Core" && !node.expandable)
    );
    assert!(!nodes.iter().any(|node| node.label == "NetFxDbg.slnx"));
    assert!(mock.process_runs().is_empty());
}

#[test]
fn msbuild_diagnostic_parser_handles_paths_ranges_and_duplicate_messages() {
    use openidea_plugin::{Position, Range, Severity};
    let error = r"  C:\src\Default.aspx.cs(12,5): error CS1002: ; expected [C:\src\App.csproj]";
    let warning = r"1>Pages\Widget.ascx.cs(7,2,8,11): warning CS0168: Unused: value [App.csproj]";
    let line_only = r"Pages\Widget.ascx.cs(10): error CS1234: Failure [keep this text]";
    let parsed = diagnostics::parse_msbuild_line(error, r"C:\src").unwrap();
    assert_eq!(parsed.file, r"C:\src\Default.aspx.cs");
    assert_eq!(
        parsed.diagnostic.range,
        Range::new(Position::new(11, 4), Position::new(11, 4))
    );
    assert_eq!(parsed.diagnostic.severity, Severity::Error);
    assert_eq!(parsed.diagnostic.code.as_deref(), Some("CS1002"));
    assert_eq!(parsed.diagnostic.source.as_deref(), Some("MSBuild"));
    assert_eq!(parsed.diagnostic.message, "; expected");
    let parsed = diagnostics::parse_msbuild_line(warning, r"C:\src").unwrap();
    assert_eq!(parsed.file, r"C:\src\Pages\Widget.ascx.cs");
    assert_eq!(
        parsed.diagnostic.range,
        Range::new(Position::new(6, 1), Position::new(7, 10))
    );
    assert_eq!(parsed.diagnostic.severity, Severity::Warning);
    assert_eq!(parsed.diagnostic.message, "Unused: value");
    let parsed = diagnostics::parse_msbuild_line(line_only, r"C:\src").unwrap();
    assert_eq!(
        parsed.diagnostic.range,
        Range::new(Position::new(9, 0), Position::new(9, 0))
    );
    assert_eq!(parsed.diagnostic.message, "Failure [keep this text]");
    assert!(diagnostics::parse_msbuild_line("Build succeeded.", "").is_none());
    assert!(diagnostics::parse_msbuild_line("file.cs(1,2,3): error CS1: invalid", "").is_none());
    let output = format!(
        "{error}\n{}\n{warning}\n{line_only}",
        error.replace(r"C:\src\Default.aspx.cs", "c:/SRC/DEFAULT.aspx.cs")
    );
    let grouped = diagnostics::parse_msbuild_output(&output, r"C:\src");
    assert_eq!(grouped.len(), 2);
    assert_eq!(grouped[r"C:\src\Default.aspx.cs"].len(), 1);
    assert_eq!(grouped[r"C:\src\Pages\Widget.ascx.cs"].len(), 2);
}

#[test]
fn build_commands_publish_failed_build_diagnostics_and_clear_on_clean() {
    let mock = workspace();
    mock.add_file(SOLUTION, "");
    mock.on_process("netfxdbg", |args, _| {
        if args == ["--version"] { return Ok(netfx_success("netfxdbg 0.4.0")); }
        match args[4].as_str() {
            "rebuild" => Ok(ProcessOutput {
                status: Some(1),
                stdout: "First.cs(3,2): warning CS1: First\n/WorkOutside/Skip.cs(1): warning CS2: Outside\n".into(),
                stderr: "Second.cs(4): error CS3: Second [Portal.csproj]\n../../Skip.cs(1): error CS4: Outside\n".into(),
            }),
            "clean" | "full" => Ok(netfx_success("")),
            mode => panic!("Unexpected build mode {mode}"),
        }
    });
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin {
        build_wait: Some(|command, project, timeout| {
            assert_eq!(timeout, 250);
            let output = host::run_command(command, project, None)?;
            Ok(host::Chunk {
                stdout: output.stdout,
                stderr: output.stderr,
                status: output.status,
            })
        }),
        ..WebFormsPlugin::default()
    };
    assert!(
        plugin
            .run_command("build-rebuild", &ctx, Some(PROJECT))
            .is_err()
    );
    let items = mock.diagnostics();
    assert_eq!(
        items.keys().map(String::as_str).collect::<Vec<_>>(),
        ["/Work/Portal/First.cs", "/Work/Portal/Second.cs"]
    );
    assert_eq!(items["/Work/Portal/Second.cs"][0].message, "Second");
    assert_eq!(plugin.published_diagnostics["/work"].len(), 2);
    plugin
        .run_command("build-clean", &ctx, Some(PROJECT))
        .unwrap();
    assert!(mock.diagnostics().is_empty());
    assert!(plugin.published_diagnostics["/work"].is_empty());
    mock.select_paths(&[SOLUTION]);
    plugin.run_command("build-solution", &ctx, None).unwrap();
    mock.select_paths(&[]);
    mock.answer_next_prompt(Some(&[SOLUTION]));
    assert!(plugin.run(ROOT, "webforms", "webforms build-solution"));
    assert!(plugin.run(ROOT, "webforms", "webforms clean"));
    assert!(plugin.run(ROOT, "webforms", "webforms rebuild"));
    let expected = [
        (PROJECT, "rebuild"),
        (PROJECT, "clean"),
        (SOLUTION, "full"),
        (SOLUTION, "full"),
        (PROJECT, "clean"),
        (PROJECT, "rebuild"),
    ];
    let runs: Vec<_> = mock
        .process_runs()
        .into_iter()
        .filter(|run| run.args != ["--version"])
        .collect();
    assert_eq!(runs.len(), expected.len());
    for (run, (path, mode)) in runs.iter().zip(expected) {
        assert_eq!(run.program, "netfxdbg");
        assert_eq!(
            run.args,
            [
                "build",
                "--project",
                path,
                "--mode",
                mode,
                "--config",
                "Debug"
            ]
        );
    }
}

#[test]
fn scaffold_validates_names_and_derives_namespace() {
    use scaffold::{ItemKind::*, derive_namespace, validate_item_name};
    assert_eq!(
        validate_item_name("  OrderList.ASPX  ", WebForm).unwrap(),
        "OrderList"
    );
    assert_eq!(
        validate_item_name("_Order2", UserControl).unwrap(),
        "_Order2"
    );
    assert_eq!(
        validate_item_name("查询.ASHX", GenericHandler).unwrap(),
        "查询"
    );
    for name in [
        "",
        "  ",
        ".aspx",
        "class",
        "while.aspx",
        "../Order",
        r"..\Order",
        "X:Order",
        "A B",
        "A\0B",
        "8Items",
        "Item-name",
        "Other.ascx",
    ] {
        assert!(
            validate_item_name(name, WebForm).is_err(),
            "Accepted {name:?}"
        );
    }
    assert!(validate_item_name(&"X".repeat(129), WebForm).is_err());
    assert_eq!(
        derive_namespace(
            "Portal.Web",
            r"C:\Work\Portal",
            "c:/work/portal/2 Orders/class/A&B"
        ),
        "Portal.Web._2_Orders._class.A_B"
    );
    assert_eq!(derive_namespace("Portal.Web", WEB, WEB), "Portal.Web");
    assert_eq!(
        derive_namespace("Portal.Web", WEB, "/Work/Portal2/Pages"),
        "Portal.Web"
    );
}

#[test]
fn scaffold_generates_matching_markup_and_csharp_types() {
    use scaffold::{ItemKind::*, generate_item_files};
    for (kind, ext, directive, base) in [
        (WebForm, "aspx", "Page", "System.Web.UI.Page"),
        (UserControl, "ascx", "Control", "System.Web.UI.UserControl"),
        (GenericHandler, "ashx", "WebHandler", "IHttpHandler"),
    ] {
        let files = generate_item_files(kind, "Sample", "Portal.Tools");
        assert_eq!(files[0].name, format!("Sample.{ext}"));
        assert!(files[0].content.starts_with(&format!("<%@ {directive} ")));
        assert!(files[0].content.contains("Portal.Tools.Sample"));
        assert!(
            files[0]
                .content
                .contains(&format!("CodeBehind=\"Sample.{ext}.cs\""))
        );
        assert_eq!(files[1].name, format!("Sample.{ext}.cs"));
        assert!(files[1].content.contains(&format!("class Sample : {base}")));
        if kind == GenericHandler {
            assert_eq!(files.len(), 2);
            assert!(
                files[1]
                    .content
                    .contains("void ProcessRequest(HttpContext context)")
            );
        } else {
            assert_eq!(files.len(), 3);
            assert_eq!(files[2].name, format!("Sample.{ext}.designer.cs"));
            assert!(files[2].content.contains("partial class Sample"));
        }
    }
}

#[test]
fn scaffold_registration_preserves_crlf_indentation_and_avoids_duplicates() {
    use scaffold::{ItemKind::*, register_items_in_csproj};
    let xml = concat!(
        "\u{feff}<Project>\r\n\t<ItemGroup>\r\n\t\t<Content Include='pages/orderlist.ASPX' />\r\n\t</ItemGroup>\r\n",
        "\t<ItemGroup>\r\n\t\t<Compile Include=\"Other.cs\">\r\n\t\t\t<DependentUpon>Other.aspx</DependentUpon>\r\n\t\t</Compile>\r\n\t</ItemGroup>\r\n</Project>\r\n"
    );
    let updated = register_items_in_csproj(xml, "Pages", WebForm, "OrderList").unwrap();
    assert!(updated.starts_with('\u{feff}'));
    assert!(!updated.replace("\r\n", "").contains('\n'));
    assert_eq!(updated.matches("<ItemGroup>").count(), 2);
    assert_eq!(updated.matches("<Content ").count(), 1);
    assert!(updated.contains("\r\n\t\t<Compile Include=\"Pages\\OrderList.aspx.cs\">\r\n\t\t\t<DependentUpon>OrderList.aspx</DependentUpon>\r\n\t\t\t<SubType>ASPXCodeBehind</SubType>"));
    assert!(updated.contains("<Compile Include=\"Pages\\OrderList.aspx.designer.cs\">"));
    assert_eq!(
        register_items_in_csproj(&updated, "pages", WebForm, "orderlist").unwrap(),
        updated
    );
    let created = register_items_in_csproj("<Project />\n", "", GenericHandler, "Handler");
    assert!(created.is_err());
    let created =
        register_items_in_csproj("<Project>\n</Project>\n", "A&B", GenericHandler, "Handler")
            .unwrap();
    assert!(
        created.contains("\n  <ItemGroup>\n    <Content Include=\"A&amp;B\\Handler.ashx\" />\n")
    );
    assert!(created.contains("<DependentUpon>Handler.ashx</DependentUpon>"));
    assert!(!created.contains("ASPXCodeBehind"));
    assert_eq!(
        register_items_in_csproj(&created, "A&B", GenericHandler, "Handler").unwrap(),
        created
    );
}

#[test]
fn new_webforms_item_writes_project_and_refuses_existing_code_behind() {
    let mock = MockHost::install().with_capabilities(&[
        "project.read",
        "project.write",
        "editor.read",
        "storage",
    ]);
    mock.set_project_root(Some(ROOT));
    mock.add_file(
        PROJECT,
        &CSPROJ.replace(
            "<PropertyGroup>",
            "<PropertyGroup><RootNamespace>Portal.Web</RootNamespace>",
        ),
    );
    mock.add_file("/Work/Portal/Web.config", "<configuration/>");
    mock.add_dir("/Work/Portal/Pages");
    mock.add_file("/Work/Portal/Pages/Existing.aspx.cs", "existing source");
    mock.select_paths(&["/Work/Portal/Pages/Existing.aspx.cs"]);
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["OrderList.aspx"]));
    plugin.run_command("new-webforms-item", &ctx, None).unwrap();
    let project = ctx.project().unwrap();
    let updated = project.read_file(PROJECT).unwrap();
    assert!(updated.contains("<Content Include=\"Pages\\OrderList.aspx\" />"));
    let markup = "/Work/Portal/Pages/OrderList.aspx";
    assert!(
        project
            .read_file(markup)
            .unwrap()
            .contains("Portal.Web.Pages.OrderList")
    );
    assert!(
        project
            .read_file(&format!("{markup}.cs"))
            .unwrap()
            .contains("partial class OrderList")
    );
    assert!(
        project
            .read_file(&format!("{markup}.designer.cs"))
            .unwrap()
            .contains("HtmlForm form1")
    );
    assert_eq!(
        mock.project_view_refreshes(),
        [("webforms-nested".into(), None)]
    );
    let editors = host::open_editors().unwrap();
    assert_eq!(editors.len(), 1);
    assert_eq!(editors[0].path, markup);
    assert!(editors[0].active);
    assert_eq!(
        mock.notifications().last().unwrap().level,
        NotificationLevel::Info
    );
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Existing"]));
    assert!(matches!(
        plugin.run_command("new-webforms-item", &ctx, Some("Portal/Pages")),
        Err(Error::Invalid(_))
    ));
    assert!(!project.exists("/Work/Portal/Pages/Existing.aspx").unwrap());
    assert_eq!(
        project
            .read_file("/Work/Portal/Pages/Existing.aspx.cs")
            .unwrap(),
        "existing source"
    );
    assert_eq!(project.read_file(PROJECT).unwrap(), updated);
}

#[test]
fn new_webforms_item_permission_denial_offers_permission_settings() {
    let mock = workspace();
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();
    mock.answer_next_prompt(Some(&["ascx"]));
    mock.answer_next_prompt(Some(&["Widget"]));
    assert!(
        matches!(plugin.run_command("new-webforms-item", &ctx, None), Err(Error::Denied(cap)) if cap == "project.write")
    );
    let project = ctx.project().unwrap();
    assert!(!project.exists("/Work/Portal/Widget.ascx").unwrap());
    assert_eq!(project.read_file(PROJECT).unwrap(), CSPROJ);
    let notices = mock.notifications_with_actions();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].notification.level, NotificationLevel::Warning);
    assert_eq!(notices[0].notification.title, "Write Permission Required");
    assert_eq!(notices[0].actions[0].label, "Open Permissions…");
    assert_eq!(notices[0].actions[0].command, "open-plugin-permissions");
    plugin
        .run_command(&notices[0].actions[0].command, &ctx, None)
        .unwrap();
    assert_eq!(mock.opened_permissions(), 1);
}

#[test]
fn scaffold_retries_every_write_failure_after_plugin_reload_without_overwriting_completed_files() {
    use scaffold::{ItemKind, generate_item_files, register_items_in_csproj};
    for (kind, choice) in [
        (ItemKind::WebForm, "aspx"),
        (ItemKind::UserControl, "ascx"),
        (ItemKind::GenericHandler, "ashx"),
    ] {
        let files = generate_item_files(kind, "Sample", "Portal");
        for failed_write in 0..=files.len() {
            for fail_after_write in [false, true] {
                let mock = MockHost::install().with_capabilities(&[
                    "project.read",
                    "project.write",
                    "editor.read",
                    "storage",
                ]);
                mock.set_project_root(Some(ROOT));
                mock.add_dir(WEB);
                mock.add_file(PROJECT, CSPROJ);
                mock.add_file("/Work/Portal/Web.config", "<configuration/>");
                let ctx = mock.invocation();
                let project = ctx.project().unwrap();
                let mut attempts = 0;
                let mut plugin = WebFormsPlugin {
                    scaffold_write: Some(Box::new(move |project, path, content| {
                        let fail = attempts == failed_write;
                        attempts += 1;
                        if fail && !fail_after_write {
                            return Err(Error::Failed("injected write failure".into()));
                        }
                        project.write_file(path, content)?;
                        if fail {
                            return Err(Error::Failed(
                                "injected failure after atomic write".into(),
                            ));
                        }
                        Ok(())
                    })),
                    ..Default::default()
                };
                mock.answer_next_prompt(Some(&[choice]));
                mock.answer_next_prompt(Some(&["Sample"]));
                assert!(
                    matches!(plugin.run_command("new-webforms-item", &ctx, Some(WEB)), Err(Error::Failed(message)) if message.contains("Retry New WebForms Item"))
                );
                let completed = failed_write + usize::from(fail_after_write);
                for (index, file) in files.iter().enumerate() {
                    let path = scanner::join_path(WEB, &file.name);
                    assert_eq!(project.exists(&path).unwrap(), index < completed);
                    if index < completed {
                        assert_eq!(project.read_file(&path).unwrap(), file.content);
                    }
                }
                let registered = register_items_in_csproj(CSPROJ, "", kind, "Sample").unwrap();
                assert_eq!(
                    project.read_file(PROJECT).unwrap(),
                    if completed > files.len() {
                        &registered
                    } else {
                        CSPROJ
                    }
                );
                assert_eq!(host::storage::keys("scaffold:").unwrap().len(), 1);
                assert!(mock.notifications().is_empty());
                assert!(mock.project_view_refreshes().is_empty());
                drop(plugin);
                let writes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
                let written = writes.clone();
                let mut retry = WebFormsPlugin {
                    scaffold_write: Some(Box::new(move |project, path, content| {
                        if path != PROJECT {
                            assert!(!project.exists(path)?);
                        }
                        written.borrow_mut().push(path.to_owned());
                        project.write_file(path, content)
                    })),
                    ..Default::default()
                };
                mock.answer_next_prompt(Some(&[choice]));
                mock.answer_next_prompt(Some(&["Sample"]));
                retry
                    .run_command("new-webforms-item", &ctx, Some(WEB))
                    .unwrap();
                assert_eq!(
                    writes.borrow().len(),
                    (files.len() + 1).saturating_sub(completed)
                );
                for file in &files {
                    assert_eq!(
                        project
                            .read_file(&scanner::join_path(WEB, &file.name))
                            .unwrap(),
                        file.content
                    );
                }
                assert_eq!(project.read_file(PROJECT).unwrap(), registered);
                assert!(host::storage::keys("scaffold:").unwrap().is_empty());
                assert_eq!(mock.notifications().len(), 1);
                assert_eq!(
                    host::open_editors().unwrap()[0].path,
                    scanner::join_path(WEB, &files[0].name)
                );
            }
        }
    }
}

#[test]
fn scaffold_retry_preserves_user_edits_and_latest_project_registration() {
    let mock = MockHost::install().with_capabilities(&[
        "project.read",
        "project.write",
        "editor.read",
        "storage",
    ]);
    mock.set_project_root(Some(ROOT));
    mock.add_dir(WEB);
    mock.add_file(PROJECT, CSPROJ);
    mock.add_file("/Work/Portal/Web.config", "<configuration/>");
    let ctx = mock.invocation();
    let project = ctx.project().unwrap();
    let markup = "/Work/Portal/Sample.aspx";
    let source = format!("{markup}.cs");
    let designer = format!("{markup}.designer.cs");
    let mut plugin = WebFormsPlugin {
        scaffold_write: Some(Box::new(|project, path, content| {
            if path.ends_with(".aspx") {
                project.write_file(path, content)
            } else {
                Err(Error::Failed("disk unavailable".into()))
            }
        })),
        ..Default::default()
    };
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Sample"]));
    assert!(
        plugin
            .run_command("new-webforms-item", &ctx, Some(WEB))
            .is_err()
    );
    let generated = project.read_file(markup).unwrap();
    project.write_file(markup, "user edited page").unwrap();
    let latest = CSPROJ.replace(
        "</Project>",
        "<ItemGroup><Compile Include=\"User.cs\" /></ItemGroup></Project>",
    );
    project.write_file(PROJECT, &latest).unwrap();
    let mut retry = WebFormsPlugin {
        scaffold_write: Some(Box::new(|_, _, _| {
            panic!("writing with a conflicting page")
        })),
        ..Default::default()
    };
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Sample"]));
    assert!(
        matches!(retry.run_command("new-webforms-item", &ctx, Some(WEB)), Err(Error::Invalid(message)) if message.contains("already exists or was edited"))
    );
    assert_eq!(project.read_file(markup).unwrap(), "user edited page");
    assert_eq!(project.read_file(PROJECT).unwrap(), latest);
    assert!(!project.exists(&source).unwrap());
    assert!(!project.exists(&designer).unwrap());
    project.write_file(markup, &generated).unwrap();
    mock.open_editor(markup, "webforms", &generated, &[]);
    mock.type_in_editor("unsaved changes");
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Sample"]));
    assert!(matches!(
        retry.run_command("new-webforms-item", &ctx, Some(WEB)),
        Err(Error::Invalid(_))
    ));
    assert_eq!(project.read_bytes(markup).unwrap(), generated.as_bytes());
    assert!(mock.editor_text().contains("unsaved changes"));
    mock.open_editor("/Work/Portal/User.cs", "csharp", "user code", &[]);
    retry.scaffold_write = None;
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Sample"]));
    retry
        .run_command("new-webforms-item", &ctx, Some(WEB))
        .unwrap();
    let registered = project.read_file(PROJECT).unwrap();
    assert!(registered.contains("<Compile Include=\"User.cs\" />"));
    assert_eq!(
        registered
            .matches("<Content Include=\"Sample.aspx\" />")
            .count(),
        1
    );
    assert!(host::storage::keys("scaffold:").unwrap().is_empty());
}

#[test]
fn scaffold_rejects_existing_identical_files_without_recovery_and_missing_storage() {
    let mock = MockHost::install().with_capabilities(&[
        "project.read",
        "project.write",
        "editor.read",
        "storage",
    ]);
    mock.set_project_root(Some(ROOT));
    mock.add_dir(WEB);
    mock.add_file(PROJECT, CSPROJ);
    mock.add_file("/Work/Portal/Web.config", "<configuration/>");
    let files = scaffold::generate_item_files(scaffold::ItemKind::WebForm, "Sample", "Portal");
    let markup = "/Work/Portal/Sample.aspx";
    mock.add_file(markup, &files[0].content);
    let mut plugin = WebFormsPlugin {
        scaffold_write: Some(Box::new(|_, _, _| panic!("writing over an existing file"))),
        ..Default::default()
    };
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Sample"]));
    assert!(matches!(
        plugin.run_command("new-webforms-item", &mock.invocation(), Some(WEB)),
        Err(Error::Invalid(_))
    ));
    assert!(host::storage::keys("scaffold:").unwrap().is_empty());
    let mock = mock.with_capabilities(&["project.read", "project.write", "editor.read"]);
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Other"]));
    assert!(
        matches!(plugin.run_command("new-webforms-item", &mock.invocation(), Some(WEB)), Err(Error::Denied(cap)) if cap == "storage")
    );
    assert!(
        !mock
            .invocation()
            .project()
            .unwrap()
            .exists("/Work/Portal/Other.aspx")
            .unwrap()
    );
}

#[test]
fn scaffold_stops_on_files_created_during_creation_and_keeps_project_edits() {
    let mock = MockHost::install().with_capabilities(&[
        "project.read",
        "project.write",
        "editor.read",
        "storage",
    ]);
    mock.set_project_root(Some(ROOT));
    mock.add_dir(WEB);
    mock.add_file(PROJECT, CSPROJ);
    mock.add_file("/Work/Portal/Web.config", "<configuration/>");
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin {
        scaffold_write: Some(Box::new(|project, path, content| {
            project.write_file(path, content)?;
            project.write_file("/Work/Portal/Sample.aspx.cs", "concurrent user file")?;
            project.write_file(
                PROJECT,
                "<Project><PropertyGroup><UserSetting>keep</UserSetting></PropertyGroup></Project>",
            )
        })),
        ..Default::default()
    };
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Sample"]));
    assert!(
        plugin
            .run_command("new-webforms-item", &ctx, Some(WEB))
            .is_err()
    );
    let project = ctx.project().unwrap();
    assert_eq!(
        project.read_file("/Work/Portal/Sample.aspx.cs").unwrap(),
        "concurrent user file"
    );
    assert!(
        !project
            .exists("/Work/Portal/Sample.aspx.designer.cs")
            .unwrap()
    );
    assert!(
        project
            .read_file(PROJECT)
            .unwrap()
            .contains("<UserSetting>keep</UserSetting>")
    );
    assert_eq!(host::storage::keys("scaffold:").unwrap().len(), 1);
    assert!(mock.notifications().is_empty());
}

#[test]
fn scaffold_registers_against_project_changes_made_during_file_creation() {
    let mock = MockHost::install().with_capabilities(&[
        "project.read",
        "project.write",
        "editor.read",
        "storage",
    ]);
    mock.set_project_root(Some(ROOT));
    mock.add_dir(WEB);
    mock.add_file(PROJECT, CSPROJ);
    mock.add_file("/Work/Portal/Web.config", "<configuration/>");
    let mut plugin = WebFormsPlugin {
        scaffold_write: Some(Box::new(|project, path, content| {
            project.write_file(path, content)?;
            if path.ends_with(".aspx") {
                project.write_file(
                    PROJECT,
                    &CSPROJ.replace(
                        "</Project>",
                        "<ItemGroup><Content Include=\"User.txt\" /></ItemGroup></Project>",
                    ),
                )?;
            }
            Ok(())
        })),
        ..Default::default()
    };
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Sample"]));
    let ctx = mock.invocation();
    plugin
        .run_command("new-webforms-item", &ctx, Some(WEB))
        .unwrap();
    let xml = ctx.project().unwrap().read_file(PROJECT).unwrap();
    assert!(xml.contains("<Content Include=\"User.txt\" />"));
    assert_eq!(
        xml.matches("<Content Include=\"Sample.aspx\" />").count(),
        1
    );
    assert!(host::storage::keys("scaffold:").unwrap().is_empty());
}

#[test]
fn scaffold_rejects_changed_pending_templates_and_invalid_recovery_before_writing() {
    let mock = MockHost::install().with_capabilities(&[
        "project.read",
        "project.write",
        "editor.read",
        "storage",
    ]);
    mock.set_project_root(Some(ROOT));
    mock.add_dir(WEB);
    mock.add_file(PROJECT, CSPROJ);
    mock.add_file("/Work/Portal/Web.config", "<configuration/>");
    let mut plugin = WebFormsPlugin {
        scaffold_write: Some(Box::new(|_, _, _| {
            Err(Error::Failed("disk unavailable".into()))
        })),
        ..Default::default()
    };
    let ctx = mock.invocation();
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Sample"]));
    assert!(
        plugin
            .run_command("new-webforms-item", &ctx, Some(WEB))
            .is_err()
    );
    let key = host::storage::keys("scaffold:").unwrap().pop().unwrap();
    let pending = host::storage::get(&key).unwrap().unwrap();
    let files =
        scaffold::generate_item_files(scaffold::ItemKind::WebForm, "Sample", "Different.Namespace");
    host::storage::set(&key, &serde_json::to_string(&files).unwrap()).unwrap();
    plugin.scaffold_write = Some(Box::new(|_, _, _| {
        panic!("writing after recovery validation failed")
    }));
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Sample"]));
    assert!(
        matches!(plugin.run_command("new-webforms-item", &ctx, Some(WEB)), Err(Error::Invalid(message)) if message.contains("different generated content"))
    );
    host::storage::set(&key, "invalid recovery JSON").unwrap();
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Sample"]));
    assert!(
        matches!(plugin.run_command("new-webforms-item", &ctx, Some(WEB)), Err(Error::Failed(message)) if message.contains("Could not read the pending"))
    );
    assert_eq!(ctx.project().unwrap().read_file(PROJECT).unwrap(), CSPROJ);
    assert!(
        !ctx.project()
            .unwrap()
            .exists("/Work/Portal/Sample.aspx")
            .unwrap()
    );
    host::storage::set(&key, &pending).unwrap();
    plugin.scaffold_write = None;
    mock.answer_next_prompt(Some(&["aspx"]));
    mock.answer_next_prompt(Some(&["Sample"]));
    plugin
        .run_command("new-webforms-item", &ctx, Some(WEB))
        .unwrap();
    assert!(host::storage::keys("scaffold:").unwrap().is_empty());
}

#[test]
fn attach_rejects_invalid_pids_and_failed_or_empty_discovery() {
    let mock = workspace();
    let mut plugin = WebFormsPlugin::default();
    let ctx = mock.invocation();
    for pid in [0, u64::from(u32::MAX) + 1] {
        assert!(
            matches!(plugin.run_command("attach-process", &ctx, Some(&pid.to_string())),
            Err(Error::Failed(message)) if message == "Invalid process ID.")
        );
    }
    assert!(mock.process_runs().is_empty());
    mock.on_process("netfxdbg", |args, _| {
        Ok(netfx_success(if args == ["--version"] {
            "netfxdbg 0.4.0"
        } else {
            "[]"
        }))
    });
    assert!(
        matches!(plugin.run_command("attach-process", &ctx, Some("1234")),
        Err(Error::Failed(message)) if message.contains("No attachable processes found"))
    );
    mock.on_process("netfxdbg", |_, _| {
        Ok(ProcessOutput {
            status: Some(1),
            stderr: "discovery failed".into(),
            ..netfx_success("")
        })
    });
    assert!(
        matches!(plugin.run_command("attach-process", &ctx, Some("1234")),
        Err(Error::Failed(message)) if message.contains("discovery failed"))
    );
    assert!(mock.notifications().is_empty());
}

#[test]
fn run_anything_suggests_and_dispatches_owned_commands() {
    let mock = workspace();
    let mut plugin = WebFormsPlugin::default();
    assert_eq!(
        plugin.suggest(ROOT, "webforms", "webforms build-s")[0].label,
        "webforms build-safe"
    );
    assert!(plugin.run(ROOT, "webforms", "webforms build-safe"));
    assert!(mock.output()["WebForms"].contains("started: netfxdbg\n"));
    let tasks = mock.tasks();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Preparing WebForms build…");
    assert!(tasks[0].ended && !tasks[0].reports.is_empty());
    assert!(!plugin.run(ROOT, "webforms", "webforms other"));
}

#[test]
fn services_details_run_events_and_stop_use_the_tracked_session() {
    let mock = workspace();
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();
    mock.set_run_configurations(vec![openidea_plugin::PluginRunConfiguration {
        id: "profile".into(),
        program: "netfxdbg".into(),
        ..Default::default()
    }]);
    prepare(
        &mut plugin,
        &mock,
        json!({"id":"profile","name":"Portal local","params":{"buildMode":"none"}}),
    )
    .unwrap();
    let run_id = host::start_run("profile", &[], false).unwrap();
    let run_key = format!("running:{run_id}");
    plugin.handle_events(
        &[Event::Other {
            kind: "run-started".into(),
            data: json!({"id":run_id,"config":"profile","debug":false}).to_string(),
        }],
        &ctx,
    );
    let view = plugin.render(services::SERVICES, None, &ctx).unwrap();
    assert_eq!(
        view.toolbar
            .iter()
            .map(|button| button.id.as_str())
            .collect::<Vec<_>>(),
        ["refresh", "scan", "health"]
    );
    let Body::Tree(rows) = view.body else {
        panic!("expected Services tree")
    };
    assert!(
        rows.iter()
            .any(|row| row.key == format!("project:{PROJECT}"))
    );
    let site_key = format!("site:{CONFIG}|Portal");
    assert!(rows.iter().any(
        |row| row.key == site_key && row.detail.as_deref().unwrap().contains("C:\\Old\\Portal")
    ));
    assert!(rows.iter().any(|row| row.key == run_key));
    assert_eq!(
        plugin.detail(services::SERVICES, &site_key, &ctx).unwrap()[1].label,
        "Bindings / Config"
    );
    assert_eq!(
        plugin.detail(services::SERVICES, &run_key, &ctx).unwrap()[1].label,
        "Command"
    );
    assert_eq!(mock.opened_urls(), ["http://localhost:8080/"]);
    plugin
        .handle(services::SERVICES, ViewEvent::Select(run_key), &ctx)
        .unwrap();
    plugin.run_command("stop-site", &ctx, None).unwrap();
    assert_eq!(mock.stopped_runs(), [run_id.clone()]);
    plugin.handle_events(
        &[Event::Other {
            kind: "run-exited".into(),
            data: json!({"id":run_id,"config":"profile","status":0,"killed":false}).to_string(),
        }],
        &ctx,
    );
    assert!(plugin.running.is_empty());
}

#[test]
fn view_messages_reply_with_context_state_and_action_identity() {
    let mock = workspace();
    mock.set_locale("zh-CN");
    mock.on_process("netfxdbg", |args, _| match args[0].as_str() {
        "--version" => Ok(netfx_success("netfxdbg 0.4.0")),
        "env" => { assert_eq!(args, ["env", "--json"]); Ok(netfx_success(r#"{"msbuilds":["tool",{"path":"other","version":null}],"frameworks":null,"iisExpress":{"x86":null,"x64":{"path":"iis"}}}"#)) }
        "ps" => { assert_eq!(args, ["ps", "--json"]); Ok(netfx_success(r#"[{"pid":1234,"name":"iisexpress.exe","bitness":"x86","commandLine":"iisexpress","site":"Portal"}]"#)) }
        _ => panic!("unexpected arguments: {args:?}"),
    });
    let mut plugin = WebFormsPlugin::default();
    for (view, request) in [
        (
            "iis-express",
            json!({"type":"request-context","projectRoot":ROOT}),
        ),
        (services::PANEL, json!({"type":"panel-init"})),
        (services::PANEL, json!({"type":"edit-run-configs"})),
    ] {
        plugin
            .handle(
                view,
                ViewEvent::Message(request.to_string()),
                &mock.invocation(),
            )
            .unwrap();
    }
    let messages = mock.view_messages();
    let values: Vec<Value> = messages
        .iter()
        .map(|(_, payload)| serde_json::from_str(payload).unwrap())
        .collect();
    assert_eq!(values[0]["locale"], "zh-CN");
    assert_eq!(values[0]["projects"][0]["use64BitIisExpress"], true);
    assert_eq!(values[0]["env"]["frameworks"], json!([]));
    assert_eq!(values[1]["processes"][0]["pid"], 1234);
    assert_eq!(
        values[2],
        json!({"type":"panel-result","ok":true,"action":"edit-run-configs"})
    );
    assert_eq!(mock.opened_edit_configurations(), [None]);
    assert!(mock.saved_run_configs().is_empty());
}

#[test]
fn health_report_localizes_the_tab_and_project_guidance() {
    let mock = workspace();
    mock.set_locale("zh-CN");
    let mut plugin = WebFormsPlugin::default();
    let scan = plugin
        .scan(&mock.invocation().project().unwrap(), false)
        .unwrap();
    let (tab, summary) = services::health_report(&json!({"netfxdbgVersion": "0.4.0"}), Some(&scan));
    assert_eq!(tab.title, "WebForms 环境与 Roslyn 体检");
    assert!(summary.contains("1 个 WebForms 项目"));
    for label in [
        "netfxdbg 版本** — 0.4.0",
        "缺少 v4.8 引用程序集",
        "缺少 IIS Express x64",
        "BuildHost-net472** — 未检测到",
    ] {
        assert!(
            tab.content.contains(label),
            "missing {label}: {}",
            tab.content
        );
    }
}

fn provider_document(
    marked: &str,
) -> (
    openidea_plugin::providers::Document,
    openidea_plugin::Position,
) {
    let offset = marked.find('|').unwrap_or(marked.len());
    let prefix = &marked[..offset];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() as u32;
    let column = prefix.rsplit('\n').next().unwrap().encode_utf16().count() as u32;
    (
        openidea_plugin::providers::Document {
            path: format!("{WEB}/Pages/Default.aspx"),
            language: "webforms".into(),
            version: 1,
            text: marked.replacen('|', "", 1),
        },
        openidea_plugin::Position::new(line, column),
    )
}

#[test]
fn attach_config_requires_dotnet_workspace_markers() {
    for marker in [
        None,
        Some("Portal.csproj"),
        Some("Portal.sln"),
        Some("Web.config"),
        Some("web.config"),
    ] {
        let mock = MockHost::install().with_capabilities(&["project.read"]);
        mock.set_project_root(Some(ROOT));
        mock.add_file("/Work/README.md", "ordinary workspace");
        mock.add_file("/Work/.gitignore", "dist/");
        if let Some(marker) = marker {
            mock.add_file(&format!("{ROOT}/Nested/{marker}"), "");
        }
        let configs = WebFormsPlugin::default().execution_configurations(ROOT);
        assert_eq!(configs.len(), usize::from(marker.is_some()), "{marker:?}");
        if !configs.is_empty() {
            assert_eq!(configs[0].launch.config.id, "netfx-attach");
        }
        assert!(mock.process_runs().is_empty());
    }
}

#[test]
fn attach_sort_prioritizes_web_hosts_and_is_stable_with_case_and_pid() {
    let mut rows = vec![
        json!({"name":"Listary.exe","pid":1}),
        json!({"name":"w3wp.exe","pid":20,"site":"A"}),
        json!({"name":"iisexpress.exe","pid":15,"site":"B"}),
        json!({"name":"IISEXPRESS.EXE","pid":11,"site":"a"}),
        json!({"name":"iisexpress","pid":10,"site":"A"}),
        json!({"name":"iisexpress.exe","pid":12,"site":"a"}),
    ];
    services::sort_processes(&mut rows);
    assert_eq!(
        rows.iter()
            .map(|row| row["pid"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [10, 11, 12, 15, 20, 1]
    );
}

#[test]
fn webforms_completes_directives_control_names_and_properties() {
    use openidea_plugin::providers::Providers;
    let mock = workspace();
    let mut plugin = WebFormsPlugin::default();
    for (markup, expected) in [
        (
            "<%@ |",
            vec![
                "Page",
                "Control",
                "Master",
                "Register",
                "Import",
                "Assembly",
                "WebHandler",
                "WebService",
                "OutputCache",
            ],
        ),
        (
            "<%@ Page | %>",
            vec![
                "Language",
                "AutoEventWireup",
                "CodeBehind",
                "CodeFile",
                "Inherits",
                "MasterPageFile",
                "Title",
                "EnableViewState",
                "ValidateRequest",
            ],
        ),
        (
            "<%@ Register | %>",
            vec!["TagPrefix", "TagName", "Src", "Namespace", "Assembly"],
        ),
        (
            "<asp:|",
            vec![
                "Button",
                "TextBox",
                "GridView",
                "UpdatePanel",
                "ValidationSummary",
            ],
        ),
        (
            "<asp:Button | />",
            vec![
                "ID",
                "runat",
                "Text",
                "CssClass",
                "Visible",
                "Enabled",
                "ToolTip",
                "AutoPostBack",
                "ValidationGroup",
                "OnClick",
                "OnRowCommand",
                "OnPreRender",
            ],
        ),
    ] {
        let (doc, at) = provider_document(markup);
        let items = plugin.completion(&doc, at, None);
        for label in expected {
            assert!(
                items.iter().any(|item| item.label == label),
                "{markup} missing {label}"
            );
        }
        if let Some(item) = items.iter().find(|item| item.label == "runat") {
            assert_eq!(item.insert_text, "runat=\"server\"");
        }
    }
    for (markup, label, expected) in [
        ("<asp:Bu|tton />", "Label", "<asp:Label />"),
        ("<%@ Pa|ge %>", "Control", "<%@ Control %>"),
    ] {
        let (doc, at) = provider_document(markup);
        let items = plugin.completion(&doc, at, None);
        let item = items.into_iter().find(|item| item.label == label).unwrap();
        let replace = item.replace.unwrap();
        let mut result = doc.text.clone();
        result.replace_range(
            replace.start.character as usize..replace.end.character as usize,
            &item.insert_text,
        );
        assert_eq!(result, expected);
    }
    assert!(mock.process_runs().is_empty());
}

#[test]
fn webforms_handler_completion_and_definition_use_single_paired_file_with_utf16_positions() {
    use openidea_plugin::providers::Providers;
    let mock = workspace();
    let source = "// 😀\r\npublic partial class Page {\r\n    protected void Save_Click(object sender, System.EventArgs e) {}\r\n    private void Reset() {}\r\n    public void Other<T>(T value) {}\r\n    // protected void Comment() {}\r\n    string text = @\"protected void Fake() {}\";\r\n    protected void 保存(object sender, EventArgs args) {}\r\n}";
    mock.add_file(&format!("{WEB}/Pages/Default.aspx.cs"), source);
    let mut plugin = WebFormsPlugin::default();
    let (doc, at) = provider_document("<asp:Button runat='server' OnClick='Sa|ve_Click' />");
    let items = plugin.completion(&doc, at, None);
    assert!(items.iter().any(|item| item.label == "Save_Click"
        && item.detail.as_ref().unwrap().contains("object sender")));
    assert!(items.iter().any(|item| item.label == "Reset"));
    assert!(items.iter().any(|item| item.label == "保存"));
    assert!(
        !items
            .iter()
            .any(|item| item.label == "Fake" || item.label == "Comment")
    );
    let locations = plugin.definition(&doc, at);
    assert_eq!(locations.len(), 1);
    assert_eq!(locations[0].path, format!("{WEB}/Pages/Default.aspx.cs"));
    assert_eq!(
        locations[0].range.start,
        openidea_plugin::Position::new(2, 19)
    );
    assert_eq!(
        locations[0].range.end,
        openidea_plugin::Position::new(2, 29)
    );
    assert!(mock.process_runs().is_empty());
}

#[test]
fn webforms_tilde_definition_uses_nested_project_on_initial_activation() {
    use openidea_plugin::providers::Providers;
    let mock = workspace();
    mock.on_own_command("open-console-url", |_| Ok(None));
    mock.add_file(&format!("{WEB}/Site.Master"), "<%@ Master %>");
    mock.add_file(
        &format!("{WEB}/Pages/PageCode.cs"),
        "protected void Click() {}",
    );
    mock.add_file(&format!("{WEB}/Widgets/Box.ascx"), "<%@ Control %>");
    let mut plugin = WebFormsPlugin::default();
    plugin.activate(&Context::default()).unwrap();
    assert!(plugin.scans.is_empty());
    assert!(plugin.editor_roots.is_empty());
    assert_eq!(plugin.execution_configurations(ROOT).len(), 1);
    assert!(plugin.editor_roots.is_empty());
    plugin.handle_events(
        &[Event::FilesChanged(openidea_plugin::FilesChanged {
            modified: vec![PROJECT.into()],
            ..Default::default()
        })],
        &mock.invocation(),
    );
    assert!(plugin.scans.is_empty());
    assert!(plugin.editor_roots.is_empty());
    for (markup, expected) in [
        (
            "<%@ Page MasterPageFile='~/Site.Ma|ster' %>",
            format!("{WEB}/Site.Master"),
        ),
        (
            "<%@ Page CodeBehind='PageCo|de.cs' %>",
            format!("{WEB}/Pages/PageCode.cs"),
        ),
        (
            "<%@ Page CodeFile='PageCo|de.cs' %>",
            format!("{WEB}/Pages/PageCode.cs"),
        ),
        (
            "<%@ Register Src='~/Widgets/Bo|x.ascx' %>",
            format!("{WEB}/Widgets/Box.ascx"),
        ),
    ] {
        let (doc, at) = provider_document(markup);
        let locations = plugin.definition(&doc, at);
        assert_eq!(locations.len(), 1, "{markup}");
        assert_eq!(locations[0].path, expected);
        assert_eq!(locations[0].range, openidea_plugin::Range::default());
    }
    assert!(plugin.scans.is_empty());
    assert!(mock.process_runs().is_empty());
}

#[test]
fn webforms_diagnostics_cover_all_five_rules_and_clear_valid_documents() {
    use openidea_plugin::diagnostics::DiagnosticsProvider;
    let mock = workspace();
    mock.add_file(
        &format!("{WEB}/Pages/Default.aspx.cs"),
        "protected void Found(object sender, EventArgs args) {}",
    );
    let mut plugin = WebFormsPlugin::default();
    let (doc, _) = provider_document(
        "<%@ Page CodeBehind='Missing.cs' %>\n<asp:Button ID='Save' />\n<asp:Button runat='server' ID='Box' />\n<asp:TextBox runat='server' ID='box' OnTextChanged='Missing' />\n<%-- unclosed",
    );
    mock.add_file(
        &format!("{WEB}/Pages/Missing.cs"),
        "protected void Found() {}",
    );
    let mut doc = doc;
    doc.text = doc
        .text
        .replace("CodeBehind='Missing.cs'", "MasterPageFile='Missing.master'");
    let diagnostics = plugin.diagnostics(&doc);
    for code in ["WF001", "WF002", "WF003", "WF004", "WF005"] {
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code.as_deref() == Some(code)),
            "missing {code}: {diagnostics:?}"
        );
    }
    assert_eq!(
        diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code.as_deref() == Some("WF002"))
            .unwrap()
            .range
            .start
            .line,
        3
    );
    let (valid, _) = provider_document("<asp:Button runat='server' ID='Save' OnClick='Found' />");
    assert!(plugin.diagnostics(&valid).is_empty());
    assert!(mock.process_runs().is_empty());
}

#[test]
fn webforms_templates_scripts_and_client_events_do_not_produce_false_warnings() {
    use openidea_plugin::diagnostics::DiagnosticsProvider;
    use openidea_plugin::providers::Providers;
    let mock = workspace();
    mock.add_file(
        &format!("{WEB}/Pages/Default.aspx.cs"),
        "protected void Found() {}",
    );
    let (doc, at) = provider_document(
        r#"<%@ Page CodeBehind="Default.aspx.cs" %>
<asp:GridView runat="server"><Columns><asp:TemplateField><ItemTemplate>
<asp:Label runat="server" Text='<%# Eval("Name") %>' /></ItemTemplate></asp:TemplateField>
<asp:BoundField /><asp:ButtonField /><asp:CommandField /><asp:HyperLinkField />
<asp:Parameter /><asp:ListItem /><ContentTemplate /><Triggers /></Columns></asp:GridView>
<button onclick="client|Click()">Save</button><button runat="server" onclick="clientClick()" />
<asp:Button runat="server" OnClientClick="return confirm('Save?')" OnClick="Found" />
<script>const template = '<asp:Button ID="Fake" />'; const compare = first < second;</script>
<SCRIPT>const another = '<asp:Label />';</SCRIPT><style>.notice::before { content: '<asp:TextBox />'; }</style>
<!-- <asp:Button /> --><%-- <asp:Label /> --%>"#,
    );
    let mut plugin = WebFormsPlugin::default();
    assert!(
        plugin.diagnostics(&doc).is_empty(),
        "{:?}",
        plugin.diagnostics(&doc)
    );
    assert!(plugin.completion(&doc, at, None).is_empty());
    assert!(plugin.definition(&doc, at).is_empty());
    for text in [
        "<%@ Page",
        "<%-- comment",
        "<% if (true) {",
        "<asp:Label Text='<%# Eval(\"Name\")' />",
        "<script>const value = '<% missing';</script>",
    ] {
        let (doc, _) = provider_document(text);
        assert!(
            plugin
                .diagnostics(&doc)
                .iter()
                .any(|diagnostic| diagnostic.code.as_deref() == Some("WF004")),
            "{text}"
        );
    }
    assert!(mock.process_runs().is_empty());
}

#[test]
fn webforms_missing_codebehind_avoids_missing_handler_false_warning_and_caps_diagnostics() {
    use openidea_plugin::diagnostics::DiagnosticsProvider;
    let _mock = workspace();
    let mut plugin = WebFormsPlugin::default();
    let (doc, _) = provider_document("<asp:Button runat='server' OnClick='InheritedHandler' />");
    assert!(plugin.diagnostics(&doc).is_empty());
    let (doc, _) = provider_document(&"<asp:Button />\n".repeat(6_000));
    assert_eq!(plugin.diagnostics(&doc).len(), 5_000);
}

#[test]
fn webforms_over_100kb_provider_calls_complete_under_25ms() {
    use openidea_plugin::diagnostics::DiagnosticsProvider;
    use openidea_plugin::providers::Providers;
    use std::time::{Duration, Instant};
    let mock = workspace();
    mock.add_file(
        &format!("{WEB}/Pages/Default.aspx.cs"),
        "protected void Found(object sender, EventArgs args) {}",
    );
    let mut text = "<asp:Label runat='server' Text='A long description for the page without a control ID' />\n".repeat(1_300);
    text.push_str("<asp:Button runat='server' OnClick='Fo|und' />");
    let (doc, at) = provider_document(&text);
    assert!(doc.text.len() > 100 * 1024);
    let mut plugin = WebFormsPlugin::default();
    let start = Instant::now();
    assert!(!plugin.completion(&doc, at, None).is_empty());
    let completion = start.elapsed();
    let start = Instant::now();
    assert_eq!(plugin.definition(&doc, at).len(), 1);
    let definition = start.elapsed();
    let start = Instant::now();
    assert!(plugin.diagnostics(&doc).is_empty());
    let diagnostics = start.elapsed();
    println!(
        "{} bytes: completion {completion:?}, definition {definition:?}, diagnostics {diagnostics:?}",
        doc.text.len()
    );
    for elapsed in [completion, definition, diagnostics] {
        assert!(elapsed < Duration::from_millis(25), "{elapsed:?}");
    }
    assert!(mock.process_runs().is_empty());
}

#[test]
fn health_checks_project_specific_targeting_packs_roslyn_web_targets_and_bitness() {
    let _mock = workspace();
    let scan = WorkspaceScan {
        projects: vec![scanner::WebFormsProject {
            name: "Portal".into(),
            target_framework: Some("v4.5.2".into()),
            use_64_bit_iis_express: Some(true),
            ..Default::default()
        }],
        ..Default::default()
    };
    let missing = json!({"frameworks":["v4.5","v4.8"],"msbuilds":[{"path":"MSBuild.exe","hasWebTargets":false}],"iisExpress":{"x86":"iisexpress.exe"},"roslyn":{"buildHostNet472Found":false,"dotnetSdks":["8.0.422"]}});
    assert!(!services::framework_installed(&missing, "v4.5.2"));
    assert_eq!(services::roslyn_readiness(&missing), (false, false));
    let report = services::health_report(&missing, Some(&scan)).0.content;
    for text in [
        "Missing v4.5.2",
        "Microsoft.NETFramework.ReferenceAssemblies.net452",
        "ASP.NET 和 Web 开发",
        "设置 → 语言和框架 → 语言服务器",
        "Required IIS Express x64 executable is missing",
    ] {
        assert!(report.contains(text), "{text}");
    }
    let installed = json!({"frameworks":[{"version":"v4.5.2","path":"reference"}],"msbuilds":[{"path":"MSBuild.exe","hasWebTargets":true}],"iisExpress":{"x64":"iisexpress.exe"},"roslyn":{"buildHostNet472Found":true,"dotnetSdks":["8.0.422","10.0.402"]}});
    assert!(services::framework_installed(&installed, "V4.5.2"));
    assert!(services::framework_installed(
        &json!({"frameworks":[],"referenceAssemblies":["v4.5.2"]}),
        "v4.5.2"
    ));
    assert_eq!(services::roslyn_readiness(&installed), (true, true));
    let report = services::health_report(&installed, Some(&scan)).0.content;
    assert!(
        !report.contains("Missing v4.5.2")
            && !report.contains("Required IIS Express x64 executable is missing")
    );
}

#[test]
fn debugger_version_validation_covers_missing_failed_old_and_compatible() {
    for version in [
        None,
        Some(""),
        Some("garbage"),
        Some("netfxdbg 0.2.0"),
        Some("netfxdbg 0.3.0"),
        Some("netfxdbg 0.4.0-preview"),
    ] {
        assert!(
            services::check_debugger_version(version).is_err(),
            "{version:?}"
        );
    }
    for version in ["netfxdbg 0.4.0", "netfxdbg 0.5.0", "netfxdbg 1.0.0\n"] {
        assert!(
            services::check_debugger_version(Some(version)).is_ok(),
            "{version}"
        );
    }
    for response in [
        None,
        Some("netfxdbg 0.3.0"),
        Some("netfxdbg 0.4.0"),
        Some("netfxdbg 0.5.0"),
    ] {
        let compatible = services::check_debugger_version(response).is_ok();
        let mock = workspace();
        mock.on_process("netfxdbg", move |args, _| {
            assert_eq!(args, ["--version"]);
            response
                .map(|text| Ok(netfx_success(text)))
                .unwrap_or_else(|| Err(Error::NotFound("netfxdbg".into())))
        });
        let mut plugin = WebFormsPlugin::default();
        let project = mock.invocation().project().unwrap();
        for _ in 0..3 {
            let result = services::ensure_debugger_version(&mut plugin, Some(&project));
            assert_eq!(result.is_ok(), compatible);
        }
        assert_eq!(mock.process_runs().len(), if compatible { 1 } else { 3 });
        let notices = mock.notifications_with_actions();
        if !compatible {
            assert_eq!(notices.len(), 1);
            assert_eq!(notices[0].actions.len(), 2);
            assert!(mock.output()["WebForms"].contains("debugger/scripts/install-local.ps1"));
        } else {
            assert!(notices.is_empty());
        }
    }
}

#[test]
fn debugger_health_recovers_after_upgrade_or_permission_grant_in_the_same_session() {
    for (starts_denied, locale, title, upgrade, panel, action_hint) in [
        (
            false,
            "zh-CN",
            "netfxdbg 未就绪",
            "查看升级说明",
            "打开面板",
            "重新运行 WebForms 体检",
        ),
        (
            true,
            "en-US",
            "netfxdbg is not ready",
            "View upgrade guide",
            "Open panel",
            "Allow `process:netfxdbg`",
        ),
    ] {
        let mock = workspace();
        mock.set_locale(locale);
        let mock = if starts_denied {
            mock.with_capabilities(&["project.read", "storage", "events"])
        } else {
            mock
        };
        mock.on_process("netfxdbg", |args, _| {
            assert_eq!(args, ["--version"]);
            Ok(netfx_success("netfxdbg 0.3.0"))
        });
        let project = mock.invocation().project().unwrap();
        let mut plugin = WebFormsPlugin::default();
        for _ in 0..2 {
            let error = services::health(&mut plugin, Some(&project), true).unwrap_err();
            assert!(error.to_string().contains(action_hint), "{error}");
            assert!(plugin.debugger_version.is_none());
        }
        let notices = mock.notifications_with_actions();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].notification.title, title);
        assert!(notices[0].notification.body.contains(action_hint));
        assert_eq!(
            notices[0]
                .actions
                .iter()
                .map(|action| (action.label.as_str(), action.command.as_str()))
                .collect::<Vec<_>>(),
            [(upgrade, "debugger-upgrade-guide"), (panel, "open-panel")]
        );

        let mock =
            mock.with_capabilities(&["project.read", "storage", "events", "process:netfxdbg"]);
        mock.on_process("netfxdbg", |args, _| match args {
            [version] if version == "--version" => Ok(netfx_success("netfxdbg 0.4.0")),
            [env, json] if env == "env" && json == "--json" => Ok(netfx_success("{}")),
            _ => panic!("Unexpected command {args:?}"),
        });
        assert_eq!(
            services::health(&mut plugin, Some(&project), true).unwrap()["netfxdbgVersion"],
            "0.4.0"
        );
        let command_count = mock.process_runs().len();
        assert_eq!(
            services::health(&mut plugin, Some(&project), false).unwrap()["netfxdbgVersion"],
            "0.4.0"
        );
        assert_eq!(mock.process_runs().len(), command_count);
        assert_eq!(mock.notifications_with_actions().len(), 1);
    }
}

#[test]
fn debugger_version_failures_block_launch_and_build_before_business_process_start() {
    for version in ["netfxdbg 0.2.0", "netfxdbg 0.3.0"] {
        let mock = workspace();
        mock.on_process("netfxdbg", move |args, _| {
            assert_eq!(args, ["--version"]);
            Ok(netfx_success(version))
        });
        let mut plugin = WebFormsPlugin::default();
        plugin.scans.insert(
            ROOT.into(),
            WorkspaceScan {
                project_root: ROOT.into(),
                ..Default::default()
            },
        );
        let project = mock.invocation().project().unwrap();
        assert!(
            prepare(
                &mut plugin,
                &mock,
                json!({"params":{"webDir":WEB,"buildMode":"none","port":"8080"}})
            )
            .is_err()
        );
        assert!(
            run_config::build(
                &mut plugin,
                Some(&project),
                PROJECT,
                "safe",
                "Debug",
                "",
                None,
                None
            )
            .is_err()
        );
        assert_eq!(mock.process_runs().len(), 2);
        assert!(mock.configuration_runs().is_empty());
        assert!(mock.output()["WebForms"].contains("0.4.0"));
    }
}

#[test]
fn debugger_version_nonzero_status_and_cancellation_do_not_accept_reported_version() {
    let mock = workspace();
    mock.on_process("netfxdbg", |_, _| {
        Ok(ProcessOutput {
            status: Some(1),
            stdout: "netfxdbg 0.4.0".into(),
            stderr: "discovery failed".into(),
        })
    });
    let mut plugin = WebFormsPlugin::default();
    assert!(services::ensure_debugger_version(&mut plugin, None).is_err());
    assert!(services::ensure_debugger_version(&mut plugin, None).is_err());
    assert_eq!(mock.process_runs().len(), 2);
    let mut plugin = WebFormsPlugin::default();
    mock.on_process("netfxdbg", |_, _| Err(Error::Cancelled));
    assert!(matches!(
        services::ensure_debugger_version(&mut plugin, None),
        Err(Error::Cancelled)
    ));
    assert!(plugin.debugger_version.is_none());
}
