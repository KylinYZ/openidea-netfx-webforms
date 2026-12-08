use super::*;
use openidea_plugin::details::Details;
use openidea_plugin::mock::MockHost;
use openidea_plugin::project_view::{NodeKind, ProjectionKind};
use openidea_plugin::syntax::{FoldKind, Highlight};
use openidea_plugin::views::{Body, ViewEvent, Views};
use openidea_plugin::{NotificationLevel, ProcessOutput};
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
            "v4.0"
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
fn app_host_debug_full_build_uses_override_and_warns_on_stale_path() {
    let mock = workspace();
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
            "v4.0"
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
    let mock = MockHost::install();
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
    assert!(mock.process_runs().is_empty());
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
    run_config::build(Some(&project), PROJECT, "safe", "Debug", "", None, None).unwrap();
    assert!(mock.output()["WebForms"].contains("started: netfxdbg\n"));
    let tasks = mock.tasks();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Building Portal.csproj…");
    assert!(tasks[0].ended);
    assert_eq!(tasks[0].reports.len(), 1);
}

#[test]
fn repeated_scans_upsert_one_configuration() {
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
        assert_eq!(
            task.reports.last(),
            Some(&(0, Some(1), Some("Portal".into())))
        );
    }
    assert_eq!(plugin.scans[ROOT].sites.len(), 1);
    assert_eq!(plugin.scans[ROOT].sites[0].config_path, CONFIG);
    assert!(mock.process_runs().is_empty());
    assert_eq!(
        mock.status_items()["webforms-status"].text,
        "WebForms 1 · IIS 0"
    );
    let configs = mock.saved_run_configs();
    assert_eq!(configs.len(), 1);
    let draft = configs.values().next().unwrap();
    assert_eq!(draft.type_id, "iis-express");
    assert!(draft.params.contains(&("buildMode".into(), "safe".into())));
    assert_eq!(
        draft.args,
        [
            "run",
            "--bitness",
            "x64",
            "--path",
            WEB,
            "--port",
            "8080",
            "--clr",
            "v4.0"
        ]
    );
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
}

#[test]
fn attach_command_and_panel_show_guidance_for_discovered_processes() {
    let mock = workspace();
    mock.on_process("netfxdbg", |args, _| {
        assert_eq!(args, ["ps", "--json"]);
        Ok(netfx_success(r#"[
            {"pid":1234,"name":"iisexpress.exe","bitness":"x86","site":"Portal","commandLine":"iisexpress.exe /site:Portal"},
            {"pid":5678,"name":"w3wp.exe","bitness":"x64","site":"Intranet"}
        ]"#))
    });
    let ctx = mock.invocation();
    let mut plugin = WebFormsPlugin::default();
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
    for (notice, pid) in notices.iter().zip([1234, 5678]) {
        assert_eq!(notice.level, NotificationLevel::Info);
        assert!(notice.body.contains(&format!(
            "Run › Attach to Process… and select PID {pid} with netfxdbg"
        )));
    }
    let output = mock.output();
    for text in [
        "iisexpress.exe (PID 1234)\nBitness: x86\nSite: Portal",
        "Command line: iisexpress.exe /site:Portal",
        "w3wp.exe (PID 5678)\nBitness: x64\nSite: Intranet",
        "To attach to w3wp.exe, run OpenIDEA as Administrator.",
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
    mock.on_process("netfxdbg", |_, _| Ok(netfx_success("[]")));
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
        (
            services::PANEL,
            json!({"type":"upsert-config","projectPath":PROJECT}),
        ),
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
        json!({"type":"panel-result","ok":true,"action":"upsert-config","projectPath":PROJECT})
    );
}
