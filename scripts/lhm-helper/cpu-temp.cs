// DUX - helper de temperatura real de CPU (se ejecuta elevado y termina solo).
//
// Lee el sensor de paquete/nucleo de la CPU con LibreHardwareMonitorLib (0.9.6) y el
// driver PawnIO, y publica la temperatura en un archivo de texto plano para que DUX la
// muestre (MetricKind::CpuTemperature). El helper es portable y NO instala nada:
// requiere que el usuario haya instalado PawnIO 2.2.0 aparte (https://pawnio.eu/).
// Sin PawnIO o sin elevacion termina con error y no escribe temperatura.
//
// Uso: cpu-temp.exe <pid_dux|0> [archivo_salida]
//   - pid_dux: proceso al que sirve; el helper termina cuando deja de existir (cada 2 s).
//   - 0: sin proceso asociado; termina a los 10 minutos.
//   - archivo_salida: por defecto <DUX_DATA_DIR o %LOCALAPPDATA%\DUX>\data\cpu_temp.txt.
//
// Protocolo del archivo: una linea "64.9\n" (un decimal, cultura invariante) escrita de
// forma atomica (temporal + MoveFileEx). Registro minimo en <carpeta>\cpu_temp.log.

using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.ServiceProcess;
using System.Text;
using System.Threading;
using LibreHardwareMonitor.Hardware;
using Microsoft.Win32;

static class Program
{
    private const int PollMs = 2000;
    private const int MaxMinutesWithoutDux = 10;
    private const int MaxLogBytes = 128 * 1024;
    private const string MutexName = "Local\\DUX.CpuTempHelper";
    private const string PawnIoUninstallKey = @"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO";
    private const int MOVEFILE_REPLACE_EXISTING = 0x1;
    private const int MOVEFILE_WRITE_THROUGH = 0x8;

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool MoveFileExW(string existingFileName, string newFileName, int flags);

    private static string _logPath;

    private static int Main(string[] args)
    {
        int pid;
        if (args.Length < 1 || !int.TryParse(args[0], NumberStyles.Integer, CultureInfo.InvariantCulture, out pid) || pid < 0)
        {
            return 2;
        }

        string output = args.Length >= 2 && !string.IsNullOrWhiteSpace(args[1])
            ? args[1]
            : Path.Combine(DefaultDataDir(), "cpu_temp.txt");
        try
        {
            string directory = Path.GetDirectoryName(Path.GetFullPath(output));
            if (!string.IsNullOrEmpty(directory))
            {
                Directory.CreateDirectory(directory);
            }
        }
        catch
        {
            return 3;
        }
        _logPath = Path.Combine(Path.GetDirectoryName(Path.GetFullPath(output)), "cpu_temp.log");

        Mutex mutex = null;
        bool ownsMutex = false;
        try
        {
            // Instancia unica: si otro helper sigue vivo (p. ej. de un DUX anterior),
            // se le da hasta 3,5 s para que detecte que su DUX murio y salga.
            bool createdNew;
            mutex = new Mutex(true, MutexName, out createdNew);
            ownsMutex = createdNew;
            if (!createdNew)
            {
                try
                {
                    ownsMutex = mutex.WaitOne(3500);
                }
                catch (AbandonedMutexException)
                {
                    ownsMutex = true;
                }
                if (!ownsMutex)
                {
                    Log("ya hay otra instancia activa del helper; no se inicia");
                    return 0;
                }
            }
            return Run(pid, output);
        }
        finally
        {
            if (mutex != null)
            {
                if (ownsMutex)
                {
                    try { mutex.ReleaseMutex(); } catch { }
                }
                mutex.Dispose();
            }
        }
    }

    private static string DefaultDataDir()
    {
        string overrideDir = Environment.GetEnvironmentVariable("DUX_DATA_DIR");
        if (!string.IsNullOrEmpty(overrideDir))
        {
            return Path.Combine(overrideDir, "data");
        }
        return Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "DUX",
            "data");
    }

    private static int Run(int pid, string output)
    {
        bool elevated = false;
        try
        {
            WindowsPrincipal principal = new WindowsPrincipal(WindowsIdentity.GetCurrent());
            elevated = principal.IsInRole(WindowsBuiltInRole.Administrator);
        }
        catch { }
        Log("inicio pid_dux=" + pid + " salida=" + output + " elevado=" + (elevated ? "si" : "no"));

        // Sin token elevado el driver PawnIO no abre el dispositivo y la lectura seria 0.
        if (!elevated)
        {
            Log("se requiere elevacion (UAC) para leer la temperatura de CPU; no se escribe salida");
            return 5;
        }
        if (pid > 0 && !ProcessAlive(pid))
        {
            Log("el proceso DUX " + pid + " no existe; fin");
            return 0;
        }

        if (!PawnIoInstalled())
        {
            // El helper no instala drivers ni toca el sistema: PawnIO lo instala el usuario aparte.
            Log("PawnIO no esta instalado; temperatura de CPU no disponible (requiere PawnIO 2.2.0 desde https://pawnio.eu/)");
            return 3;
        }
        Log("PawnIO " + PawnIoVersion() + " detectado");
        EnsurePawnIoService();

        Computer computer = new Computer();
        computer.IsCpuEnabled = true;
        try
        {
            computer.Open();
        }
        catch (Exception ex)
        {
            Log("Open de LibreHardwareMonitorLib fallo: " + ex.Message);
            try { computer.Close(); } catch { }
            return 4;
        }

        DateTime started = DateTime.UtcNow;
        bool firstWrite = true;
        bool loggedNoValue = false;
        int failures = 0;
        try
        {
            while (true)
            {
                if (pid > 0)
                {
                    if (!ProcessAlive(pid))
                    {
                        Log("el proceso DUX " + pid + " termino; fin del helper");
                        break;
                    }
                }
                else if (DateTime.UtcNow - started > TimeSpan.FromMinutes(MaxMinutesWithoutDux))
                {
                    Log("sin PID de DUX tras " + MaxMinutesWithoutDux + " min; fin del helper");
                    break;
                }

                string sensorName = null;
                float? value = null;
                try
                {
                    value = ReadCpuTemperature(computer, out sensorName);
                    failures = 0;
                }
                catch (Exception ex)
                {
                    failures++;
                    if (failures <= 3 || failures % 30 == 0)
                    {
                        Log("lectura fallo (" + failures + "): " + ex.Message);
                    }
                }

                if (value.HasValue)
                {
                    loggedNoValue = false;
                    string text = value.Value.ToString("0.0", CultureInfo.InvariantCulture) + "\n";
                    if (WriteAtomic(output, text))
                    {
                        if (firstWrite)
                        {
                            Log("primera lectura: " + sensorName + " = "
                                + value.Value.ToString("0.00", CultureInfo.InvariantCulture) + " C");
                            firstWrite = false;
                        }
                    }
                }
                else if (!loggedNoValue)
                {
                    Log("sin lectura valida de temperatura de CPU; la salida se dejara vencer");
                    loggedNoValue = true;
                }

                Thread.Sleep(PollMs);
            }
        }
        finally
        {
            try { computer.Close(); } catch { }
            // Al terminar de forma limpia se retira la ultima lectura para no dejar un valor viejo.
            try
            {
                if (File.Exists(output))
                {
                    File.Delete(output);
                }
            }
            catch { }
            Log("fin");
        }
        return 0;
    }

    private static bool ProcessAlive(int pid)
    {
        if (pid <= 0)
        {
            return false;
        }
        try
        {
            using (Process process = Process.GetProcessById(pid))
            {
                return !process.HasExited;
            }
        }
        catch (ArgumentException)
        {
            return false;
        }
        catch (InvalidOperationException)
        {
            return false;
        }
    }

    private static bool PawnIoInstalled()
    {
        return !string.IsNullOrEmpty(PawnIoVersion());
    }

    private static string PawnIoVersion()
    {
        try
        {
            using (RegistryKey key = Registry.LocalMachine.OpenSubKey(PawnIoUninstallKey))
            {
                if (key == null)
                {
                    return null;
                }
                string version = key.GetValue("DisplayVersion") as string;
                return string.IsNullOrEmpty(version) ? null : version;
            }
        }
        catch
        {
            return null;
        }
    }

    /// <summary>El driver PawnIO es de inicio bajo demanda; se asegura de que este arrancado.</summary>
    private static void EnsurePawnIoService()
    {
        try
        {
            using (ServiceController service = new ServiceController("PawnIO"))
            {
                if (service.Status == ServiceControllerStatus.Running)
                {
                    return;
                }
                if (service.Status == ServiceControllerStatus.StartPending)
                {
                    service.WaitForStatus(ServiceControllerStatus.Running, TimeSpan.FromSeconds(8));
                    return;
                }
                service.Start();
                service.WaitForStatus(ServiceControllerStatus.Running, TimeSpan.FromSeconds(8));
                Log("servicio PawnIO iniciado");
            }
        }
        catch (Exception ex)
        {
            Log("no se pudo asegurar el servicio PawnIO: " + ex.Message);
        }
    }

    private static float? ReadCpuTemperature(Computer computer, out string sensorName)
    {
        sensorName = null;
        float? best = null;
        int bestScore = int.MinValue;
        foreach (IHardware hardware in computer.Hardware)
        {
            VisitCpu(hardware, ref best, ref bestScore, ref sensorName);
        }
        return best;
    }

    private static void VisitCpu(IHardware hardware, ref float? best, ref int bestScore, ref string sensorName)
    {
        if (hardware.HardwareType == HardwareType.Cpu)
        {
            hardware.Update();
            foreach (ISensor sensor in hardware.Sensors)
            {
                if (sensor.SensorType != SensorType.Temperature || !sensor.Value.HasValue)
                {
                    continue;
                }
                float value = sensor.Value.Value;
                // Sin driver o sin sensor LHM devuelve 0; solo vale un valor fisicamente plausible.
                if (float.IsNaN(value) || float.IsInfinity(value) || value <= 0.1f || value > 150.0f)
                {
                    continue;
                }
                int score = TemperatureScore(sensor.Name);
                if (best == null || score > bestScore || (score == bestScore && value > best.Value))
                {
                    best = value;
                    bestScore = score;
                    sensorName = hardware.Name + ": " + sensor.Name;
                }
            }
        }
        if (hardware.SubHardware != null)
        {
            foreach (IHardware sub in hardware.SubHardware)
            {
                VisitCpu(sub, ref best, ref bestScore, ref sensorName);
            }
        }
    }

    /// <summary>Prefiere el paquete/core de la CPU frente a otros sensores de temperatura.</summary>
    private static int TemperatureScore(string name)
    {
        string sensor = (name ?? string.Empty).ToLowerInvariant();
        if (sensor.Contains("tctl/tdie")) return 100;
        if (sensor == "cpu package" || sensor.EndsWith(" cpu package")) return 95;
        if (sensor.Contains("package")) return 90;
        if (sensor.Contains("tctl") || sensor.Contains("tdie")) return 85;
        if (sensor.Contains("core average")) return 80;
        if (sensor.Contains("cpu")) return 70;
        return 10;
    }

    /// <summary>Escritura atomica: archivo temporal + reemplazo con MoveFileExW.</summary>
    private static bool WriteAtomic(string path, string content)
    {
        string temporary = path + ".tmp";
        try
        {
            File.WriteAllText(temporary, content, new UTF8Encoding(false));
            for (int attempt = 0; attempt < 5; attempt++)
            {
                if (MoveFileExW(temporary, path, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH))
                {
                    return true;
                }
                Thread.Sleep(20);
            }
            File.Copy(temporary, path, true);
            File.Delete(temporary);
            return true;
        }
        catch (Exception ex)
        {
            Log("no se pudo escribir " + path + ": " + ex.Message);
            try
            {
                if (File.Exists(temporary))
                {
                    File.Delete(temporary);
                }
            }
            catch { }
            return false;
        }
    }

    /// <summary>Registro minimo; si supera 128 KiB se reinicia para no crecer sin limite.</summary>
    private static void Log(string message)
    {
        if (string.IsNullOrEmpty(_logPath))
        {
            return;
        }
        lock (typeof(Program))
        {
            try
            {
                FileInfo info = new FileInfo(_logPath);
                if (info.Exists && info.Length > MaxLogBytes)
                {
                    File.Delete(_logPath);
                }
                string line = DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture)
                    + " " + message + Environment.NewLine;
                File.AppendAllText(_logPath, line, new UTF8Encoding(false));
            }
            catch { }
        }
    }
}
