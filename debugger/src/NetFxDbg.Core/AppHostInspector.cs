using System.Xml.Linq;
using System.Xml;
using System.Text.Json.Serialization;

namespace NetFxDbg.Core;

public sealed record AppBinding([property: JsonPropertyName("protocol")] string Protocol, [property: JsonPropertyName("bindingInformation")] string BindingInformation, [property: JsonPropertyName("port")] int Port, [property: JsonPropertyName("host")] string Host, [property: JsonPropertyName("url")] string Url);
public sealed record AppApplication([property: JsonPropertyName("path")] string Path, [property: JsonPropertyName("physicalPath")] string PhysicalPath, [property: JsonPropertyName("physicalPathExists")] bool PhysicalPathExists);
public sealed record AppSite([property: JsonPropertyName("name")] string Name, [property: JsonPropertyName("id")] string Id, [property: JsonPropertyName("configPath")] string ConfigPath, [property: JsonPropertyName("physicalPath")] string PhysicalPath, [property: JsonPropertyName("physicalPathExists")] bool PhysicalPathExists, [property: JsonPropertyName("bindings")] AppBinding[] Bindings, [property: JsonPropertyName("applications")] AppApplication[] Applications);
public sealed record AppHostConfig([property: JsonPropertyName("configPath")] string ConfigPath, [property: JsonPropertyName("sites")] AppSite[] Sites);
public sealed record AppHostInspection([property: JsonPropertyName("projectRoot")] string ProjectRoot, [property: JsonPropertyName("configPath")] string? ConfigPath, [property: JsonPropertyName("sites")] AppSite[] Sites, [property: JsonPropertyName("configs")] AppHostConfig[] Configs);

public sealed class AppHostInspector
{
    public AppHostInspection Inspect(string projectRoot)
    {
        var root = SecurityValidator.Canonicalize(projectRoot); if (!Directory.Exists(root)) throw new DirectoryNotFoundException(root);
        SecurityValidator.RejectReparsePoints(root);
        var configs = Scan(root, Path.Combine(root, ".vs")).Select(Parse).ToArray();
        return new AppHostInspection(root, configs.FirstOrDefault()?.ConfigPath, configs.SelectMany(config => config.Sites).ToArray(), configs);
    }
    private static IEnumerable<string> Scan(string root, string directory)
    {
        SecurityValidator.ValidateDirectoryWithinRoot(root, directory);
        if (!Directory.Exists(directory)) yield break;
        foreach (var path in Directory.EnumerateFiles(directory, "applicationhost.config")) yield return SecurityValidator.ValidateDirectoryWithinRoot(root, path);
        foreach (var nested in Directory.EnumerateDirectories(directory))
            foreach (var config in Scan(root, SecurityValidator.ValidateDirectoryWithinRoot(root, nested))) yield return config;
    }
    private static AppHostConfig Parse(string path)
    {
        using var reader = XmlReader.Create(path, new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null });
        var doc = XDocument.Load(reader, LoadOptions.PreserveWhitespace); XNamespace empty = "";
        var sites = (doc.Root?.Element("system.applicationHost")?.Element("sites")?.Elements("site") ?? []).Select(site => {
            var bindings = site.Element(empty + "bindings")?.Elements(empty + "binding").Select(binding => {
                var info = (string?)binding.Attribute("bindingInformation") ?? ""; var hostSeparator = info.LastIndexOf(':'); var portSeparator = hostSeparator > 0 ? info.LastIndexOf(':', hostSeparator - 1) : -1;
                var host = hostSeparator >= 0 ? info[(hostSeparator + 1)..] : ""; var port = portSeparator >= 0 && int.TryParse(info[(portSeparator + 1)..hostSeparator], out var parsed) ? parsed : 0;
                return new AppBinding((string?)binding.Attribute("protocol") ?? "", info, port, host, $"{binding.Attribute("protocol")?.Value}://{(string.IsNullOrEmpty(host) ? "localhost" : host)}:{port}"); }).ToArray() ?? [];
            var applications = site.Elements(empty + "application").SelectMany(application => application.Elements(empty + "virtualDirectory").Select(app => { var physical = Environment.ExpandEnvironmentVariables((string?)app.Attribute("physicalPath") ?? ""); var appPath = ((string?)application.Attribute("path") ?? "/").TrimEnd('/') + "/" + ((string?)app.Attribute("path") ?? "/").Trim('/'); appPath = appPath.TrimEnd('/'); if (appPath.Length == 0) appPath = "/"; return new AppApplication(appPath, physical, Directory.Exists(physical)); })).ToArray();
            var rootApplication = applications.FirstOrDefault(application => application.Path == "/") ?? applications.FirstOrDefault();
            return new AppSite((string?)site.Attribute("name") ?? "", (string?)site.Attribute("id") ?? "", path, rootApplication?.PhysicalPath ?? "", rootApplication?.PhysicalPathExists ?? false, bindings, applications);
        }).ToArray(); return new AppHostConfig(path, sites);
    }
}
