// The installer and, built with REMOVE, the uninstaller. For one Windows account, without
// administrator rights. Built by build.ps1 with the C# compiler every Windows has.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using Microsoft.Win32;

[assembly: AssemblyTitle("Mach Nine")]
[assembly: AssemblyProduct("Mach Nine")]

static class Setup {
    const string Name = "Mach Nine";
    // The same entry that `mach9 install` writes, so that there is only ever one.
    const string Key = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\MachNine";
    static readonly string[] Programs = { "mach9.exe", "mach9-app.exe" };
    static readonly Environment.SpecialFolder[] Folders = { Environment.SpecialFolder.DesktopDirectory, Environment.SpecialFolder.Programs };

    static string root = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", Name);
    static bool quiet;
    // Everything in one folder, and nothing in Windows' own settings.
    static bool trial = false;

    static string App { get { return Path.Combine(root, "mach9-app.exe"); } }
    static string Remover { get { return Path.Combine(root, "Uninstall.exe"); } }

    static string Link(Environment.SpecialFolder folder) {
        return Path.Combine(trial ? Path.Combine(root, "links", folder.ToString()) : Environment.GetFolderPath(folder), Name + ".lnk");
    }

    static dynamic Shortcut(string file) {
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
        return shell.CreateShortcut(file);
    }

    static bool Same(string a, string b) {
        return a != null && b != null && string.Equals(a.TrimEnd('\\'), b.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase);
    }

    static bool Running() {
        foreach (var program in Programs)
            foreach (var process in Process.GetProcessesByName(Path.GetFileNameWithoutExtension(program)))
                using (process) {
                    try { if (Same(process.MainModule.FileName, Path.Combine(root, program))) return true; }
                    catch (System.ComponentModel.Win32Exception) { }
                    catch (InvalidOperationException) { }
                }
        return false;
    }

    static void WaitUntilClosed() {
        while (Running()) {
            if (quiet) throw new Exception("Mach Nine is running. Close it first.");
            if (MessageBox.Show("Mach Nine is running. Close it, then choose Retry.", Name, MessageBoxButtons.RetryCancel, MessageBoxIcon.Information) != DialogResult.Retry)
                throw new OperationCanceledException();
        }
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr SendMessageTimeout(IntPtr window, uint message, UIntPtr w, string l, uint flags, uint timeout, out UIntPtr result);

    // PATH with our folder at its end, or without it. Everything else in it stays as it is written.
    static string Rewritten(string path, bool wanted) {
        var parts = new List<string>();
        bool there = false;
        foreach (var part in path.Split(';')) {
            if (Same(Environment.ExpandEnvironmentVariables(part.Trim().Trim('"')), root)) {
                there = true;
                if (!wanted) continue;
            }
            parts.Add(part);
        }
        if (there == wanted) return path;
        if (!wanted) return string.Join(";", parts);
        return path.Length == 0 || path.EndsWith(";") ? path + root : path + ";" + root;
    }

    static void OnPath(bool wanted) {
        using (var k = Registry.CurrentUser.CreateSubKey("Environment")) {
            object old = k.GetValue("Path", null, RegistryValueOptions.DoNotExpandEnvironmentNames);
            // Not text: not ours to touch.
            if (old != null && !(old is string)) return;
            string path = (string)old ?? "";
            string now = Rewritten(path, wanted);
            if (now == path) return;
            k.SetValue("Path", now, old == null ? RegistryValueKind.ExpandString : k.GetValueKind("Path"));
        }
        UIntPtr ignored;
        SendMessageTimeout((IntPtr)0xffff, 0x1A, UIntPtr.Zero, "Environment", 2, 2000, out ignored);
    }

    static void Remove() {
        foreach (var program in Programs) File.Delete(Path.Combine(root, program));
        File.Delete(Path.Combine(root, "LICENSE.txt"));
        string skill = Path.Combine(root, @"skills\mach-nine");
        if (Directory.Exists(skill)) File.Delete(Path.Combine(skill, "SKILL.md"));
        foreach (var folder in Folders) {
            string file = Link(folder);
            if (File.Exists(file) && Same((string)Shortcut(file).TargetPath, App)) File.Delete(file);
        }
        if (!trial) {
            OnPath(false);
            bool ours;
            using (var k = Registry.CurrentUser.OpenSubKey(Key)) ours = k != null && Same(k.GetValue("InstallLocation") as string, root);
            if (ours) Registry.CurrentUser.DeleteSubKeyTree(Key, false);
        }
        // A running program cannot be deleted, but it can be moved away.
        if (File.Exists(Remover)) {
            try { File.Move(Remover, Path.Combine(Path.GetTempPath(), "mach9-" + Guid.NewGuid() + ".exe")); }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        }
        // Only what is empty: whatever else is in there is not ours.
        foreach (var folder in new[] { skill, Path.Combine(root, "skills"), root }) {
            try { Directory.Delete(folder); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }

#if !REMOVE
    static void Install() {
        using (var zip = new ZipArchive(Assembly.GetExecutingAssembly().GetManifestResourceStream("payload"), ZipArchiveMode.Read))
            foreach (var entry in zip.Entries) {
                string path = Path.Combine(root, entry.FullName.Replace('/', '\\'));
                Directory.CreateDirectory(Path.GetDirectoryName(path));
                string part = path + ".new";
                File.Delete(part);
                try {
                    entry.ExtractToFile(part);
                    if (File.Exists(path)) File.Replace(part, path, null); else File.Move(part, path);
                } finally { File.Delete(part); }
            }
        foreach (var folder in Folders) {
            string file = Link(folder);
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            dynamic s = Shortcut(file);
            s.TargetPath = App; s.Arguments = ""; s.IconLocation = App + ",0";
            s.WorkingDirectory = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            s.Description = "Say what you want; Claude does it on this PC";
            s.Save();
        }
        if (trial) return;
        using (var k = Registry.CurrentUser.CreateSubKey(Key)) {
            k.SetValue("DisplayName", Name);
            k.SetValue("DisplayVersion", Assembly.GetExecutingAssembly().GetName().Version.ToString(3));
            k.SetValue("DisplayIcon", App);
            k.SetValue("Publisher", "ClayMStamper");
            k.SetValue("InstallLocation", root);
            k.SetValue("UninstallString", "\"" + Remover + "\"");
            k.SetValue("QuietUninstallString", "\"" + Remover + "\" /S");
            k.SetValue("NoModify", 1);
            k.SetValue("NoRepair", 1);
        }
        OnPath(true);
    }

    static void Expect(bool good, string what) { if (!good) throw new Exception(what); }

    static void Try() {
        trial = quiet = true;
        root = Path.Combine(Path.GetTempPath(), "mach9-setup-" + Guid.NewGuid());
        // Twice: the second time is an update.
        Install(); Install();
        foreach (var program in Programs) Expect(File.Exists(Path.Combine(root, program)), program + " is missing");
        Expect(File.Exists(Remover), "the uninstaller is missing");
        Expect(File.Exists(Path.Combine(root, @"skills\mach-nine\SKILL.md")), "the skill is missing");
        foreach (var f in Folders) Expect(Same((string)Shortcut(Link(f)).TargetPath, App), "a shortcut is wrong");
        string kept = Path.Combine(root, "mine.txt");
        File.WriteAllText(kept, "mine");
        Remove();
        foreach (var f in Folders) Expect(!File.Exists(Link(f)), "a shortcut was left");
        foreach (var program in Programs) Expect(!File.Exists(Path.Combine(root, program)), program + " was left");
        Expect(File.Exists(kept), "a file that is not ours was deleted");
        foreach (var path in new[] { "", @"C:\a", @"C:\a;", @"%USERPROFILE%\b;;C:\a b" }) {
            string with = Rewritten(path, true);
            Expect(with.EndsWith(root) && Rewritten(with, true) == with, "PATH: not added once to " + path);
            Expect(Rewritten(with, false).TrimEnd(';') == path.TrimEnd(';'), "PATH: changed " + path);
            Expect(Rewritten(path, false) == path, "PATH: touched " + path);
        }
        Directory.Delete(root, true);
        // Also where parts of it are gone already.
        Install();
        Directory.Delete(Path.Combine(root, "skills"), true);
        File.Delete(App);
        Remove();
        Expect(!Directory.Exists(Path.Combine(root, "skills")) && !File.Exists(Path.Combine(root, "mach9.exe")), "a second removal failed");
        if (Directory.Exists(root)) Directory.Delete(root, true);
    }
#endif

    [STAThread]
    static int Main(string[] args) {
        string arg = args.Length == 1 ? args[0].ToLowerInvariant() : "";
        try {
            quiet = arg == "/s";
            Application.EnableVisualStyles();
#if REMOVE
            // Where it stands, wherever that is.
            root = Path.GetDirectoryName(Application.ExecutablePath);
            if (!quiet && MessageBox.Show("Remove Mach Nine from this PC?\n\nYour preferences, permissions and history stay in the .mach9 folder of your user folder.", Name, MessageBoxButtons.OKCancel, MessageBoxIcon.Question) != DialogResult.OK) return 1;
            WaitUntilClosed();
            Remove();
            if (!quiet) MessageBox.Show("Mach Nine is removed.", Name, MessageBoxButtons.OK, MessageBoxIcon.Information);
#else
            if (arg == "--try") { Try(); Console.WriteLine("PASS"); return 0; }
            string version = Assembly.GetExecutingAssembly().GetName().Version.ToString(3);
            if (!quiet && MessageBox.Show("Install Mach Nine " + version + " for your Windows account?\n\n" + root + "\n\nIt goes into the Start menu, on the desktop and on your PATH. An older version there is replaced; your preferences stay.", Name, MessageBoxButtons.OKCancel, MessageBoxIcon.Information) != DialogResult.OK) return 1;
            WaitUntilClosed();
            Install();
            if (!quiet) {
                string cargo = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), @".cargo\bin\mach9.exe");
                string other = File.Exists(cargo) ? "\n\nThere is also one from cargo, which a terminal may find first. `cargo uninstall mach9` removes it." : "";
                if (MessageBox.Show("Mach Nine is installed. It needs the Claude CLI, signed in." + other + "\n\nOpen it now?", Name, MessageBoxButtons.YesNo, MessageBoxIcon.Information) == DialogResult.Yes)
                    Process.Start(new ProcessStartInfo(App) { WorkingDirectory = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile) });
            }
#endif
            return 0;
        } catch (OperationCanceledException) { return 1; }
        catch (Exception e) {
            if (quiet) Console.Error.WriteLine(e); else MessageBox.Show(e.Message, Name, MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 2;
        }
    }
}
