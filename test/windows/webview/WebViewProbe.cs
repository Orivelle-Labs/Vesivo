// Native engine capability check. No product IPC, Feishu traffic or user browser data.
using System;
using System.Collections.Generic;
using System.IO;
using System.Security.Principal;
using System.Text;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

sealed class WebViewProbe : Form
{
    const string MainPage = "http://tauri.localhost/index.html";
    const string Login = "https://accounts.vesivo.invalid/login";
    const string Marker = "vesivo_synthetic";
    readonly string directory;
    readonly Dictionary<string, object> evidence = new Dictionary<string, object>();
    readonly TaskCompletionSource<bool> acknowledged = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
    string stage = "ordinary_user";
    int messages;
    int rejected;

    sealed class ProbeFailure : Exception
    {
        public ProbeFailure(string reason) : base(reason) { }
    }

    WebViewProbe(string path)
    {
        directory = path;
        Text = "Vesivo - WebView2 synthetic test";
        ShowInTaskbar = false;
        Width = 450;
        Height = 300;
    }

    static void Require(bool condition, string reason)
    {
        if (!condition) throw new ProbeFailure(reason);
    }

    static async Task Navigate(CoreWebView2 core, string url, bool allowed)
    {
        var done = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        EventHandler<CoreWebView2NavigationCompletedEventArgs> listener = (sender, args) =>
            done.TrySetResult(allowed ? args.IsSuccess :
                !args.IsSuccess && args.WebErrorStatus == CoreWebView2WebErrorStatus.OperationCanceled);
        core.NavigationCompleted += listener;
        try
        {
            core.Navigate(url);
            Require(await done.Task && (!allowed || core.Source == url), "Unexpected navigation outcome");
        }
        finally { core.NavigationCompleted -= listener; }
    }

    async Task<WebView2> Open(string folder, bool main)
    {
        string url = main ? MainPage : Login;
        var options = new CoreWebView2EnvironmentOptions();
        options.AdditionalBrowserArguments = "--disable-background-networking --disable-component-update --disable-sync --host-resolver-rules=\"MAP * ~NOTFOUND\"";
        var root = Path.Combine(directory, folder);
        var env = await CoreWebView2Environment.CreateAsync(null, root, options);
        Require(String.Equals(Path.GetFullPath(env.UserDataFolder).TrimEnd('\\'), root, StringComparison.OrdinalIgnoreCase), "Unexpected browser data location");
        var controller = env.CreateCoreWebView2ControllerOptions();
        controller.IsInPrivateModeEnabled = true;
        var view = new WebView2 { Dock = DockStyle.Fill };
        Controls.Add(view);
        view.BringToFront();
        await view.EnsureCoreWebView2Async(env, controller);
        var core = view.CoreWebView2;
        Require(core.Profile.IsInPrivateModeEnabled, "Private profile unavailable");
        if (main) evidence["runtime"] = env.BrowserVersionString;
        core.Settings.AreDevToolsEnabled = false;
        core.Settings.AreHostObjectsAllowed = false;
        core.Settings.IsWebMessageEnabled = main;
        core.PermissionRequested += (sender, e) => e.State = CoreWebView2PermissionState.Deny;
        core.NewWindowRequested += (sender, e) => e.Handled = true;
        core.DownloadStarting += (sender, e) => e.Cancel = true;
        core.NavigationStarting += (sender, e) =>
        {
            e.Cancel = e.Uri != url;
            if (e.Cancel) rejected++;
        };
        // Intercept every request. Neither a real network nor a listening local server is used.
        core.AddWebResourceRequestedFilter("*", CoreWebView2WebResourceContext.All, CoreWebView2WebResourceRequestSourceKinds.All);
        core.WebResourceRequested += (sender, e) =>
        {
            bool page = e.Request.Uri == url && e.Request.Method == "GET";
            var body = Encoding.UTF8.GetBytes(page ? "<!doctype html><title>Vesivo P0</title><p>Synthetic page</p>" : "");
            e.Response = env.CreateWebResourceResponse(new MemoryStream(body), page ? 200 : 403, page ? "OK" : "Forbidden",
                "Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'");
        };
        core.WebMessageReceived += (sender, e) =>
        {
            messages++;
            if (main && e.Source == MainPage && core.Source == MainPage && e.TryGetWebMessageAsString() == "probe")
                acknowledged.TrySetResult(true);
        };
        await Navigate(core, url, true);
        Require(await core.ExecuteScriptAsync("document.title === 'Vesivo P0' && location.origin === '" + new Uri(url).GetLeftPart(UriPartial.Authority) + "'") == "true",
            "Unexpected document or origin");
        return view;
    }

    async Task Test()
    {
        var identity = WindowsIdentity.GetCurrent();
        Require(!new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator), "Elevated WebView test");
        evidence["elevated"] = false;
        stage = "main_origin_and_message";
        using (var main = await Open("main", true))
        {
            await main.CoreWebView2.ExecuteScriptAsync("window.chrome.webview.postMessage('probe')");
            await acknowledged.Task;
            evidence["main_origin"] = "http://tauri.localhost";
            stage = "synthetic_login";
            using (var first = await Open("attempt1", false))
            {
                var auth = first.CoreWebView2;
                Require(!auth.Settings.IsWebMessageEnabled && !auth.Settings.AreHostObjectsAllowed, "Auth bridge must be disabled");
                Require(await auth.ExecuteScriptAsync("document.cookie = '" + Marker + "=first; Secure; SameSite=Strict; Path=/';" +
                    "localStorage.setItem('probe','first'); document.cookie === '" + Marker + "=first' && localStorage.getItem('probe') === 'first'") == "true",
                    "Synthetic login state was not created");
                Require((await auth.CookieManager.GetCookiesAsync(Login)).Exists(cookie => cookie.Name == Marker), "Missing cookie control");
                Require(!(await main.CoreWebView2.CookieManager.GetCookiesAsync(Login)).Exists(cookie => cookie.Name == Marker), "Login reached main profile");
                evidence["separate_cookie_stores"] = true;

                stage = "auth_access_denied";
                await auth.ExecuteScriptAsync("try { window.chrome.webview.postMessage('probe'); } catch (_) {}");
                await Navigate(auth, MainPage, false);
                Require(auth.Source == Login && rejected == 1 && messages == 1, "Login was able to access main window");
                evidence["auth_navigation_blocked"] = true;
                evidence["auth_bridge_disabled"] = true;
            }
            stage = "fresh_authorization";
            using (var second = await Open("attempt2", false))
            {
                Require(await second.CoreWebView2.ExecuteScriptAsync("document.cookie === '' && localStorage.getItem('probe') === null") == "true",
                    "Login state leaked across attempts");
            }
            Require(messages == 1 && main.CoreWebView2.Source == MainPage, "Unexpected message or main navigation");
            evidence["fresh_attempt"] = true;
            evidence["in_private"] = true;
        }
    }

    protected override async void OnShown(EventArgs e)
    {
        base.OnShown(e);
        evidence["scope"] = "native_webview2_synthetic";
        evidence["status"] = "failed";
        try
        {
            var test = Test();
            if (await Task.WhenAny(test, Task.Delay(75000)) != test) throw new TimeoutException();
            await test;
            evidence["status"] = "passed";
        }
        catch (Exception ex)
        {
            evidence["step"] = stage;
            evidence["error"] = ex.GetType().Name;
            evidence["hresult"] = ex.HResult.ToString("X8");
            if (ex is ProbeFailure) evidence["assertion"] = ex.Message;
        }
        Close();
    }

    [STAThread]
    static int Main(string[] args)
    {
        if (args.Length != 1) return 2;
        string path = Path.GetFullPath(args[0]).TrimEnd('\\');
        Directory.CreateDirectory(path);
        if (Directory.GetFileSystemEntries(path).Length != 0) return 2;
        Application.EnableVisualStyles();
        using (var probe = new WebViewProbe(path))
        {
            Application.Run(probe);
            var report = probe.evidence;
            File.WriteAllText(Path.Combine(path, "webview.json"), new JavaScriptSerializer().Serialize(report), new UTF8Encoding(false));
            return report.ContainsKey("status") && (string)report["status"] == "passed" ? 0 : 1;
        }
    }
}
