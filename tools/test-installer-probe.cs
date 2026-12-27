// Stand-in used only by the isolated Inno Setup smoke test.
using System;
using System.IO;
internal static class Probe {
    static void Main() {
        File.AppendAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "restarted.txt"), "ok");
    }
}
