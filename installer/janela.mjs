// A janela e o ícone perto do relógio, vistos de fora do Coolhead. SÓ para máquina descartável.
import { out, powershell, until } from "./tela.mjs";

/** O mesmo recado que o Windows manda quando a pessoa clica no ícone, em `tray.rs`. */
const CALLED = 0x8001;
export const LEFT_CLICK = 0x400;
export const RIGHT_CLICK = 0x7b;

export const TYPES = `
  Add-Type -TypeDefinition @'
    using System;
    using System.Runtime.InteropServices;
    public static class Corner {
      [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
      [StructLayout(LayoutKind.Sequential)] struct Id { public int Size; public IntPtr Window; public uint Number; public Guid Name; }
      [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref Id id, out Rect rect);
      [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string type, string title);
      [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
      [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
      [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr window);
      [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
      [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr window, int x, int y, int width, int height, bool draw);
      [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
      [DllImport("user32.dll", SetLastError = true)] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
      [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
      public static IntPtr Window() { return FindWindow("Tauri Window", "Coolhead"); }
      public static IntPtr Tray() { return FindWindow("CoolheadBandeja", null); }
      /// O nome é o que o app dá ao ícone. Sem ele, vale a janela e o número.
      public static string Icon() {
        Rect rect;
        Id id = new Id { Name = new Guid("11520766-9122-469d-b7a2-edc5747e15ac") };
        id.Size = Marshal.SizeOf(id);
        if (Shell_NotifyIconGetRect(ref id, out rect) == 0) return "sim";
        id.Name = Guid.Empty; id.Window = Tray(); id.Number = 1;
        return id.Window != IntPtr.Zero && Shell_NotifyIconGetRect(ref id, out rect) == 0 ? "sim, sem nome" : "não";
      }
      public static void Press(params byte[] keys) {
        foreach (byte key in keys) keybd_event(key, 0, 0, IntPtr.Zero);
        Array.Reverse(keys);
        foreach (byte key in keys) keybd_event(key, 0, 2, IntPtr.Zero);
      }
    }
'@
`;
const ask = (command) => powershell(TYPES + command);

/** `state`: "bandeja", "barra" (minimizada do jeito normal), "maximizada", "normal" ou "sem janela". */
export const look = () =>
  JSON.parse(
    ask(`
    $window = [Corner]::Window()
    $rect = New-Object Corner+Rect
    [void][Corner]::GetWindowRect($window, [ref]$rect)
    $state = if ($window -eq 0) { 'sem janela' } elseif (-not [Corner]::IsWindowVisible($window)) { 'bandeja' }
      elseif ([Corner]::IsIconic($window)) { 'barra' } elseif ([Corner]::IsZoomed($window)) { 'maximizada' } else { 'normal' }
    @{ state = $state; place = "$($rect.L) $($rect.T) $($rect.R) $($rect.B)"; icon = [Corner]::Icon()
      front = [Corner]::GetForegroundWindow() -eq $window; ids = @(Get-Process Coolhead -ErrorAction Ignore | ForEach-Object Id) -join ' '
    } | ConvertTo-Json -Compress`),
  );
/** Espera a janela ficar como se quer e devolve o que viu por último. */
export async function becomes(state, seconds = 20) {
  let seen;
  await until(() => (seen = look()).state === state, seconds);
  return seen;
}
export const move = () => ask("[void][Corner]::MoveWindow([Corner]::Window(), 20, 20, 980, 660, $true)");
/** O que o clique no botão da barra de tarefas manda. */
export const taskbar = () => ask("[void][Corner]::PostMessage([Corner]::Window(), 0x112, [IntPtr]0xF020, [IntPtr]::Zero)");
export const poke = (what, x = 400, y = 400) =>
  `[Corner]::PostMessage([Corner]::Tray(), ${CALLED}, [IntPtr]${x + y * 65536}, [IntPtr]${what})`;
export const icon = (what) => ask(poke(what));
export const press = (...keys) => ask(`[Corner]::Press([byte[]](${keys.join(", ")}))`);
/** Escolhe no menu aberto pela primeira letra. */
export const letter = (key) =>
  ask(`[void][Corner]::PostMessage([Corner]::Tray(), 0x102, [IntPtr]${key.charCodeAt(0)}, [IntPtr]::Zero)`);
export const hasMenu = () => ask("[Corner]::FindWindow('#32768', $null) -ne 0") === "True";

/** Clica de verdade no ícone, dentro da setinha se for o caso. Devolve o que achou. */
export const realClick = () =>
  ask(`
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
    $root = [Windows.Automation.AutomationElement]::RootElement
    function Find([string]$pattern) {
      foreach ($window in $root.FindAll('Children', [Windows.Automation.Condition]::TrueCondition)) {
        if ($window.Current.ClassName -notin 'Shell_TrayWnd', 'NotifyIconOverflowWindow', 'TopLevelWindowForOverflowXamlIsland') { continue }
        foreach ($item in $window.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition)) {
          if ($item.Current.Name -match $pattern -and $item.Current.ControlType.ProgrammaticName -match 'Button|ListItem') { return $item }
        }
      }
    }
    function Click($item) {
      $pattern = $null
      if ($item.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) { $pattern.Invoke() } else { 'sem Invoke' }
    }
    $item = Find '^Coolhead$'
    if (-not $item) {
      $arrow = Find 'hidden icons|ícones ocultos'
      if ($arrow) { Click $arrow; Start-Sleep 2; $item = Find '^Coolhead$' }
    }
    if ($item) { Click $item; "achou: $($item.Current.ClassName)" } else { 'não achou' }`);

export const screen = (name) =>
  powershell(`
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $area = [Windows.Forms.SystemInformation]::VirtualScreen
    $image = New-Object Drawing.Bitmap $area.Width, $area.Height
    [Drawing.Graphics]::FromImage($image).CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
    $image.Save([IO.Path]::GetFullPath('${out}/${name}.png'))`);
