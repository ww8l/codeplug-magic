# Yaesu's own ADMS-10, its real windows and transfer thread, against a
# simulated FT-70D: read an image from the "radio", dump what the memory grid
# and the Set window show, then write it back and record every byte and when.
#
# ADMS-10 uses .NET's SerialPort, which will not open a named pipe, and the VM
# has no serial port. So SerialPort's Open, Close, IsOpen, BytesToRead, Read,
# Write and GetPortNames are redirected in this process to the radio below;
# everything above them is Yaesu's code, unmodified. 32-bit PowerShell only
# (the redirect is an x86 jump). ⚠ The radio is this file's, not Yaesu's: it
# shows what ADMS-10 sends and accepts, never what a real FT-70D would do.
# Set $exe (ADMS10.exe), $img (a clone image) and $out (a path prefix) first.
$ErrorActionPreference = 'Stop'
if ([IntPtr]::Size -ne 4) { throw 'run this in the 32-bit PowerShell' }
[Environment]::CurrentDirectory = [IO.Path]::GetDirectoryName($exe)
Add-Type -ReferencedAssemblies System, System.Drawing, System.Windows.Forms -TypeDefinition @'
using System; using System.Collections.Generic; using System.Diagnostics; using System.Drawing;
using System.IO; using System.IO.Ports; using System.Reflection; using System.Runtime.CompilerServices;
using System.Runtime.InteropServices; using System.Text; using System.Windows.Forms;

public static class Radio {
    public static byte[] Image; public static bool Sending;   // Sending: the radio sends
    public static StringBuilder Log = new StringBuilder();
    public static List<string> Writes = new List<string>(); public static MemoryStream Got = new MemoryStream();
    static readonly Stopwatch W = Stopwatch.StartNew(); static readonly object L = new object();
    static byte[] q = new byte[0]; static int pos; static double from; static bool open;
    const double PerMs = 3.84;                                 // 38400 baud, 10 bits a byte
    static double Now { get { return W.Elapsed.TotalMilliseconds; } }
    public static void Note(string s) { lock (L) Log.AppendLine(Now.ToString("0.0") + " " + s); }
    static void Queue(byte[] b, double delay) { q = b; pos = 0; from = Now + delay; }
    static int Ready() { double n = (Now - from) * PerMs; return n <= 0 ? 0 : Math.Min(q.Length, (int)n) - pos; }
    static byte[] Part(int at, int n) { byte[] b = new byte[n]; Array.Copy(Image, at, b, 0, n); return b; }
    public static string[] Names() { return new string[] { "COM9" }; }
    public static void Open(SerialPort p) { lock (L) {
        open = true; Got = new MemoryStream(); Writes.Clear();
        Log.AppendLine(Now.ToString("0.0") + " open " + p.PortName + " " + p.BaudRate + " " + p.DataBits + " " + p.Parity + " " + p.StopBits
            + " " + p.Handshake + " DTR=" + p.DtrEnable + " RTS=" + p.RtsEnable);
        if (Sending) Queue(Part(0, 10), 700); else Queue(new byte[0], 0); } }
    public static void Close(SerialPort p) { if (open) Note("close"); open = false; }
    public static bool IsOpen(SerialPort p) { return open; }
    public static int Avail(SerialPort p) { lock (L) return Math.Max(0, Ready()); }
    public static int Read(SerialPort p, byte[] b, int off, int n) { lock (L) {
        n = Math.Min(n, Ready()); Array.Copy(q, pos, b, off, n); pos += n; return n; } }
    public static void Write(SerialPort p, byte[] b, int off, int n) { lock (L) {
        Writes.Add(Now.ToString("0.00", System.Globalization.CultureInfo.InvariantCulture) + " " + n); Got.Write(b, off, n);
        if (Sending) { if (n == 1 && b[off] == 6 && Got.Length == 1) Queue(Part(10, Image.Length - 10), 20); }
        else if (Got.Length == 10) Queue(new byte[] { 6 }, 50); } }
}

public static class Hook {
    [DllImport("kernel32")] static extern bool VirtualProtect(IntPtr a, IntPtr n, uint p, out uint o);
    [DllImport("kernel32")] static extern bool FlushInstructionCache(IntPtr h, IntPtr a, IntPtr n);
    [DllImport("kernel32")] static extern IntPtr GetCurrentProcess();
    static IntPtr Body(MethodBase m) {
        RuntimeHelpers.PrepareMethod(m.MethodHandle);
        IntPtr a = m.MethodHandle.GetFunctionPointer();
        for (int i = 0; i < 4 && Marshal.ReadByte(a) == 0xE9; i++) a = new IntPtr(a.ToInt32() + 5 + Marshal.ReadInt32(a, 1));
        return a;
    }
    static void Jump(MethodBase f, string to) {
        IntPtr a = Body(f), b = Body(typeof(Radio).GetMethod(to)); uint o;
        if (!VirtualProtect(a, new IntPtr(5), 0x40, out o)) throw new Exception("VirtualProtect");
        Marshal.WriteInt32(a, 1, b.ToInt32() - a.ToInt32() - 5); Marshal.WriteByte(a, 0xE9);
        FlushInstructionCache(GetCurrentProcess(), a, new IntPtr(5));
    }
    public static void All() {
        Type s = typeof(SerialPort), bs = typeof(byte[]), i = typeof(int); Type[] rw = { bs, i, i };
        Jump(s.GetMethod("GetPortNames"), "Names"); Jump(s.GetMethod("Open"), "Open"); Jump(s.GetMethod("Close"), "Close");
        Jump(s.GetProperty("IsOpen").GetGetMethod(), "IsOpen"); Jump(s.GetProperty("BytesToRead").GetGetMethod(), "Avail");
        Jump(s.GetMethod("Read", rw), "Read"); Jump(s.GetMethod("Write", rw), "Write");
    }
}

public static class Drive {
    const BindingFlags B = BindingFlags.Instance | BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic;
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32")] static extern bool EnumThreadWindows(uint t, EnumProc f, IntPtr l);
    [DllImport("user32")] static extern bool EnumChildWindows(IntPtr h, EnumProc f, IntPtr l);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("kernel32")] static extern uint GetCurrentThreadId();
    static string outp; static Form main; static int step; static string dump = "";
    static object F(object o, string n) { return o.GetType().GetField(n, B).GetValue(o); }
    static string Q(object v) { return v == null ? "" : v.ToString().Replace("\t", " ").Replace("\n", " ").Replace("\r", ""); }
    static Form Find(string n) { foreach (Form f in Application.OpenForms) if (f.GetType().Name == n) return f; return null; }
    static void Shot(Control c, string n) {
        try { using (Bitmap b = new Bitmap(c.Width, c.Height)) { c.DrawToBitmap(b, new Rectangle(0, 0, c.Width, c.Height)); b.Save(outp + "_" + n + ".png"); } }
        catch (Exception e) { Radio.Note("no picture " + n + ": " + e.Message); } }
    static void Later(string menu) { ToolStripItem m = (ToolStripItem)F(main, menu); main.BeginInvoke(new MethodInvoker(m.PerformClick)); }
    static void Boxes() {
        EnumThreadWindows(GetCurrentThreadId(), delegate(IntPtr h, IntPtr l) {
            StringBuilder c = new StringBuilder(64); GetClassName(h, c, 64);
            if (c.ToString() == "#32770") { string t = "";
                EnumChildWindows(h, delegate(IntPtr k, IntPtr m) { StringBuilder s = new StringBuilder(512); GetWindowText(k, s, 512); t += "|" + s; return true; }, IntPtr.Zero);
                Radio.Note("MESSAGE BOX " + t); PostMessage(h, 0x10, IntPtr.Zero, IntPtr.Zero); }
            return true; }, IntPtr.Zero); }
    static void Controls(Control c, StringBuilder s) {
        foreach (Control k in c.Controls) {
            if (k is ComboBox || k is TextBox) s.AppendLine("SET\t" + k.Name + "\t" + Q(k.Text) + "\t" + (k is ComboBox ? ((ComboBox)k).SelectedIndex : -1));
            Controls(k, s); } }
    static void Tabs(Control c, string n) {
        foreach (Control k in c.Controls) { TabControl t = k as TabControl;
            if (t != null) for (int i = 0; i < t.TabPages.Count; i++) { t.SelectedIndex = i; Application.DoEvents(); Shot(c.FindForm(), n + i); }
            else Tabs(k, n); } }
    static void Grid(Form df) {
        StringBuilder s = new StringBuilder();
        foreach (string g in new string[] { "dgv_Normal", "dgv_Skip", "dgv_Pms", "dgv_Home", "dgv_Vfo", "dgv_Wx" }) {
            DataGridView d = (DataGridView)F(df, g);
            s.Append("HEAD\t" + g); foreach (DataGridViewColumn c in d.Columns) s.Append("\t" + Q(c.HeaderText)); s.AppendLine();
            foreach (DataGridViewRow r in d.Rows) { if (Q(r.Cells[1].Value) == "") continue;
                s.Append("ROW\t" + g + "\t" + Q(r.HeaderCell.Value)); foreach (DataGridViewCell c in r.Cells) s.Append("\t" + Q(c.Value)); s.AppendLine(); } }
        dump += s; }
    static void Tick(object o, EventArgs e) {
        Boxes();
        Form p = Find("SerialProtocol");
        if (p != null) { Button b = (Button)F(p, "btn_BerCancel");
            if (b.Text == "Close" && b.Enabled) { Radio.Note("window says: " + ((Label)F(p, "lbl_percentage")).Text); Shot(p, "proto" + step); b.PerformClick(); }
            return; }
        Form rf = Find("SerialRecvForm"); if (rf != null) { if (step == 1) { step = 2; Shot(rf, "recv"); ((Button)F(rf, "btn_RxMsgOK")).PerformClick(); } return; }
        Form sf = Find("SerialSendForm"); if (sf != null) { if (step == 4) { step = 5; Shot(sf, "send"); ((Button)F(sf, "btn_TxMsgOK")).PerformClick(); } return; }
        Form st = Find("SetForm"); if (st != null) { if (step == 3) { step = 31; StringBuilder s = new StringBuilder(); Controls(st, s); dump += s; Shot(st, "set"); Tabs(st, "set"); st.Close(); } return; }
        if (main.ActiveMdiChild == null) return;
        if (((ToolStripStatusLabel)F(main, "StatusLabel")).Text != "Ready") return;
        if (step == 0) { step = 1; Later("menu_ComRead"); }
        else if (step == 2) { step = 3; Radio.Note("read done"); File.WriteAllBytes(outp + "_readsent.bin", Radio.Got.ToArray()); Grid(main.ActiveMdiChild); Shot(main.ActiveMdiChild, "grid"); Later("menu_SetMode"); }
        else if (step == 31) { step = 4; Radio.Sending = false; Later("menu_ComWrite"); }
        else if (step == 5) { step = 6; Radio.Note("write done"); Finish(); } }
    static void Finish() {
        File.WriteAllBytes(outp + "_written.bin", Radio.Got.ToArray()); File.WriteAllLines(outp + "_writes.txt", Radio.Writes.ToArray());
        File.WriteAllText(outp + "_screen.txt", dump); File.WriteAllText(outp + "_log.txt", Radio.Log.ToString());
        Process.GetCurrentProcess().Kill(); }                  // never its own exit, which saves its settings
    public static void Run(string exe, string img, string prefix) {
        outp = prefix; Radio.Image = File.ReadAllBytes(img); Radio.Sending = true;
        Application.ThreadException += delegate(object o, System.Threading.ThreadExceptionEventArgs x) { Radio.Note("EXCEPTION " + x.Exception); File.WriteAllText(outp + "_log.txt", Radio.Log.ToString()); };
        Hook.All();
        SerialPort t = new SerialPort(); if (SerialPort.GetPortNames()[0] != "COM9" || t.IsOpen || t.BytesToRead != 0) throw new Exception("the redirect did not take");
        Assembly a = Assembly.LoadFrom(exe);
        object s = a.GetType("ADMS10.Settings", true).GetProperty("Instance", B).GetValue(null, null);
        s.GetType().GetProperty("Language").SetValue(s, 1, null); s.GetType().GetProperty("ComPortName").SetValue(s, "COM9", null);
        Application.EnableVisualStyles();
        main = (Form)Activator.CreateInstance(a.GetType("ADMS10.AdmsForm", true));
        Timer k = new Timer(); k.Interval = 200; k.Tick += Tick; k.Start();
        System.Threading.Timer stop = new System.Threading.Timer(delegate { Radio.Note("GAVE UP at step " + step); Finish(); }, null, 170000, -1);
        Application.Run(main); GC.KeepAlive(stop); }
}
'@
[Drive]::Run($exe, $img, $out)
