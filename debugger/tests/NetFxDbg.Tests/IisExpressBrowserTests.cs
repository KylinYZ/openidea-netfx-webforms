using System.ComponentModel;
using System.Text;
using NetFxDbg.Core;
using Xunit;

namespace NetFxDbg.Tests;

public sealed class IisExpressBrowserTests
{
    private static readonly Uri StartPage = new("http://localhost:18088/Default.aspx?collections=1");

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task OpensExactlyOnceAfterIisAndConfigurationAreReady(bool configuredFirst)
    {
        var opened = new List<Uri>();
        var errors = new List<string>();
        var browser = new IisExpressBrowser(StartPage, errors.Add, opened.Add);
        await Relay(browser, "Starting IIS Express ...");
        if (configuredFirst) browser.ConfigurationDone();
        Assert.Empty(opened);

        await Relay(browser, "IIS Express is running.\r\nIIS Express is running.");
        if (!configuredFirst) Assert.Empty(opened);
        browser.ConfigurationDone();
        browser.Finish(stopped: false);
        Assert.Equal(StartPage, Assert.Single(opened));
        Assert.Empty(errors);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ProcessExitBeforeReadinessDoesNotOpenBrowser(bool stopped)
    {
        var opened = new List<Uri>();
        var errors = new List<string>();
        var browser = new IisExpressBrowser(StartPage, errors.Add, opened.Add);
        browser.ConfigurationDone();
        await Relay(browser, "Failed to register URL");
        browser.Finish(stopped);
        await Relay(browser, "IIS Express is running.");
        Assert.Empty(opened);
        if (stopped) Assert.Empty(errors);
        else Assert.Contains("在就绪前已退出", Assert.Single(errors));
    }

    [Fact]
    public async Task BrowserLaunchFailureReportsTheManualUrl()
    {
        var errors = new List<string>();
        var browser = new IisExpressBrowser(StartPage, errors.Add, _ => throw new Win32Exception());
        browser.ConfigurationDone();
        await Relay(browser, "IIS Express is running.");
        Assert.Contains("请手动访问 " + StartPage.AbsoluteUri, Assert.Single(errors));
    }

    [Theory]
    [InlineData("file:///C:/test.html")]
    [InlineData("https://a:b@localhost/Default.aspx")]
    [InlineData("http://localhost/Default.aspx\n")]
    public void RejectsNonWebOrCredentialedUrls(string url) =>
        Assert.Throws<ArgumentException>(() => LaunchOptions.ParseBrowserUrl(url));

    private static async Task Relay(IisExpressBrowser browser, string text)
    {
        using var reader = new StreamReader(new MemoryStream(Encoding.UTF8.GetBytes(text)));
        await browser.RelayOutputAsync(reader, _ => { });
    }
}
