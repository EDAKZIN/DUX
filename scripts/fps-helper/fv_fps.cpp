// Sidecar de FPS de DUX basado en NVIDIA FrameView SDK (ver LEEME.md de esta carpeta).
//
// Uso: fv-fps.exe <pid_dux>
//
// - Inicia una sesion del SDK (FvSvc se arranca sola por trigger ETW del SDK, sin UAC).
// - Cada ~400 ms lee AvgFPS/FPSLow/FPS99/RenderPresentLatency/ProcessName, descarta dwm.exe,
//   el proceso propio, el PID de DUX, procesos de otra sesion y valores fuera de rango
//   (el centinela 9999 del SDK), y escribe por stdout:
//       fps,<pid>,<nombre>,<avg_fps>,<low1_fps>,<p99_fps>,<latencia_ms>
//   una vez por proceso y ciclo, terminando cada ciclo con la linea "tick".
// - Antes del primer ciclo escribe "ready".
// - Termina de forma ordenada (StopSession/DestroySession/Shutdown) cuando DUX cierra stdin
//   (EOF), cuando muere el proceso <pid_dux> o cuando stdout deja de poder escribirse.
//
// Compilar con scripts/build-fps-helper.ps1 (MSVC + FrameView SDK instalado en la maquina).

#include <windows.h>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <iterator>
#include <map>
#include <string>
#include <utility>
#include <vector>

#include "FvSDK.h"

namespace {

constexpr DWORD kPeriodoMs = 400;
constexpr size_t kMaxMuestras = 4096;
constexpr size_t kMaxFilas = 64;
constexpr size_t kMaxNombre = 64;

volatile LONG g_parar = 0;

// Hilo que espera EOF en stdin: DUX cierra su extremo al parar o si el proceso muere.
DWORD WINAPI hilo_stdin(LPVOID)
{
    HANDLE entrada = GetStdHandle(STD_INPUT_HANDLE);
    if (entrada == nullptr || entrada == INVALID_HANDLE_VALUE) {
        return 0;
    }
    if (GetFileType(entrada) != FILE_TYPE_PIPE) {
        // Lanzado a mano desde una consola: no hay tuberia que vigilar.
        return 0;
    }
    char buffer[64];
    DWORD leidos = 0;
    while (ReadFile(entrada, buffer, sizeof(buffer), &leidos, nullptr) && leidos > 0) {
        // DUX no escribe en stdin; se ignora cualquier byte y se sigue esperando el EOF.
    }
    InterlockedExchange(&g_parar, 1);
    return 0;
}

bool es_finito(double valor)
{
    return std::isfinite(valor) != 0;
}

// El SDK devuelve 9999 como "sin datos"; se descartan tambien valores no finitos o enormes.
bool fps_valido(double fps)
{
    return es_finito(fps) && fps > 0.0 && fps < 9000.0;
}

bool nombre_igual_ci(const std::string& a, const char* b)
{
    return _stricmp(a.c_str(), b) == 0;
}

std::string nombre_desde_exe(DWORD pid)
{
    HANDLE proceso = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (proceso == nullptr) {
        return "desconocido";
    }
    wchar_t ruta[1024];
    DWORD tam = static_cast<DWORD>(std::size(ruta));
    std::string resultado = "desconocido";
    if (QueryFullProcessImageNameW(proceso, 0, ruta, &tam)) {
        const wchar_t* barra = wcsrchr(ruta, L'\\');
        const wchar_t* base = barra != nullptr ? barra + 1 : ruta;
        char utf8[512];
        int n = WideCharToMultiByte(CP_UTF8, 0, base, -1, utf8, sizeof(utf8), nullptr, nullptr);
        if (n > 0) {
            resultado = utf8;
        }
    }
    CloseHandle(proceso);
    return resultado;
}

// Deja el nombre en ASCII imprimible, sin comas ni saltos de linea, y truncado.
std::string sanitizar_nombre(const char* bruto, size_t maximo, DWORD pid)
{
    std::string salida;
    size_t i = 0;
    if (bruto != nullptr) {
        for (; i < maximo && bruto[i] != '\0'; ++i) {
            unsigned char c = static_cast<unsigned char>(bruto[i]);
            if (c >= 0x20 && c <= 0x7E && c != ',') {
                salida.push_back(static_cast<char>(c));
            } else {
                salida.push_back('_');
            }
            if (salida.size() >= kMaxNombre) {
                break;
            }
        }
    }
    while (!salida.empty() && salida.front() == ' ') {
        salida.erase(salida.begin());
    }
    while (!salida.empty() && salida.back() == ' ') {
        salida.pop_back();
    }
    if (salida.empty()) {
        salida = nombre_desde_exe(pid);
    }
    return salida;
}

bool excluido_por_nombre(const std::string& nombre)
{
    return nombre_igual_ci(nombre, "dwm.exe") || nombre_igual_ci(nombre, "dwm")
        || nombre_igual_ci(nombre, "dux.exe") || nombre_igual_ci(nombre, "fv-fps.exe");
}

// Lee una metrica con el patron del SDK: primera llamada para contar, segunda para llenar.
// `Samples` debe conservar su `version` por defecto (la pone el constructor de Samples_v1).
template <typename T>
bool leer_metrica(FvSession sesion, FvMetricType tipo, std::vector<T>& salida)
{
    salida.clear();
    Samples muestras;
    muestras.type = tipo;
    FvStatus estado = FvSDK_ReadData(sesion, &muestras, 1);
    if (estado != FV_SUCCESS && estado != FV_MORE_DATA && estado != FV_INSUFFICIENT_BUFFER) {
        return false;
    }
    size_t cantidad = muestras.mNumSamples;
    if (cantidad == 0) {
        return true;
    }
    if (cantidad > kMaxMuestras) {
        cantidad = kMaxMuestras;
    }
    salida.assign(cantidad, T());
    muestras.mData = salida.data();
    estado = FvSDK_ReadData(sesion, &muestras, 1);
    if (estado != FV_SUCCESS && estado != FV_MORE_DATA) {
        salida.clear();
        return false;
    }
    if (muestras.mNumSamples < salida.size()) {
        salida.resize(muestras.mNumSamples);
    }
    return true;
}

struct Fila
{
    unsigned long long pid = 0;
    unsigned long long swap = 0;
    double fps = 0.0;
    double low1 = 0.0;
    double p99 = 0.0;
    double latencia = 0.0;
    std::string nombre;
};

using Clave = std::pair<unsigned long long, unsigned long long>;

// Devuelve false si stdout ya no acepta escritura (DUX murio).
bool escribir_linea(const char* texto)
{
    if (std::fputs(texto, stdout) < 0) {
        return false;
    }
    return true;
}

bool emitir_muestra(FvSession sesion, DWORD pid_propio, DWORD pid_dux, DWORD sesion_propia)
{
    std::vector<AvgFPS> medias;
    std::vector<FPSLow> bajos;
    std::vector<FPS99> p99s;
    std::vector<RenderPresentLatency> latencias;
    std::vector<ProcessName> nombres;

    leer_metrica(sesion, eAvgFPS, medias);
    leer_metrica(sesion, eFPSLow, bajos);
    leer_metrica(sesion, eFPS99, p99s);
    leer_metrica(sesion, eRenderPresentLatency, latencias);
    leer_metrica(sesion, eProcessName, nombres);

    std::map<Clave, Fila> por_swap;
    for (const AvgFPS& media : medias) {
        const FPS& f = media.mFPS;
        if (!fps_valido(f.AvgFPS)) {
            continue;
        }
        Fila& fila = por_swap[{f.PID, f.SwapChain}];
        fila.pid = f.PID;
        fila.swap = f.SwapChain;
        fila.fps = f.AvgFPS;
    }
    for (const FPSLow& bajo : bajos) {
        const FPS& f = bajo.mFPS;
        auto it = por_swap.find({f.PID, f.SwapChain});
        if (it != por_swap.end() && es_finito(f.AvgFPS) && f.AvgFPS > 0.0 && f.AvgFPS < 9000.0) {
            it->second.low1 = f.AvgFPS;
        }
    }
    for (const FPS99& p99 : p99s) {
        const FPS& f = p99.mFPS;
        auto it = por_swap.find({f.PID, f.SwapChain});
        if (it != por_swap.end() && es_finito(f.AvgFPS) && f.AvgFPS > 0.0 && f.AvgFPS < 9000.0) {
            it->second.p99 = f.AvgFPS;
        }
    }
    for (const RenderPresentLatency& lat : latencias) {
        const FPS& f = lat.mFPS;
        auto it = por_swap.find({f.PID, f.SwapChain});
        if (it != por_swap.end() && es_finito(f.AvgFPS) && f.AvgFPS >= 0.0) {
            it->second.latencia = f.AvgFPS;
        }
    }

    std::map<unsigned long long, std::string> nombres_por_pid;
    for (const ProcessName& nombre : nombres) {
        nombres_por_pid[nombre.PID] = sanitizar_nombre(nombre.name, FVSDK_PROCESS_NAME_SIZE, static_cast<DWORD>(nombre.PID));
    }

    // Se elige, por proceso, el swapchain con mas FPS (si tiene varios, p. ej. UI y juego).
    std::map<unsigned long long, Fila> mejores;
    for (const auto& entrada : por_swap) {
        const Fila& fila = entrada.second;
        if (fila.pid == 0 || fila.pid > 0xFFFFFFFFull) {
            continue;
        }
        DWORD pid = static_cast<DWORD>(fila.pid);
        if (pid == pid_propio || pid == pid_dux) {
            continue;
        }
        auto nombre_it = nombres_por_pid.find(fila.pid);
        Fila copia = fila;
        copia.nombre = nombre_it != nombres_por_pid.end() ? nombre_it->second
                                                          : sanitizar_nombre(nullptr, 0, pid);
        if (excluido_por_nombre(copia.nombre)) {
            continue;
        }
        DWORD sesion_pid = 0;
        if (!ProcessIdToSessionId(pid, &sesion_pid) || sesion_pid != sesion_propia) {
            continue;
        }
        auto actual = mejores.find(fila.pid);
        if (actual == mejores.end() || copia.fps > actual->second.fps) {
            mejores[fila.pid] = std::move(copia);
        }
    }

    std::vector<Fila> ordenadas;
    ordenadas.reserve(mejores.size());
    for (auto& entrada : mejores) {
        ordenadas.push_back(entrada.second);
    }
    size_t limite = ordenadas.size() < kMaxFilas ? ordenadas.size() : kMaxFilas;
    // Orden estable por FPS descendente para que la salida sea legible.
    for (size_t i = 0; i < limite; ++i) {
        for (size_t j = i + 1; j < ordenadas.size(); ++j) {
            if (ordenadas[j].fps > ordenadas[i].fps) {
                std::swap(ordenadas[i], ordenadas[j]);
            }
        }
    }

    char linea[512];
    for (size_t i = 0; i < limite; ++i) {
        const Fila& fila = ordenadas[i];
        int n = std::snprintf(
            linea, sizeof(linea), "fps,%llu,%s,%.3f,%.3f,%.3f,%.3f\n",
            fila.pid, fila.nombre.c_str(), fila.fps, fila.low1, fila.p99, fila.latencia);
        if (n <= 0 || !escribir_linea(linea)) {
            return false;
        }
    }
    if (!escribir_linea("tick\n")) {
        return false;
    }
    if (std::fflush(stdout) != 0 || std::ferror(stdout)) {
        return false;
    }
    return true;
}

void esperar_periodo(HANDLE proceso_dux)
{
    const ULONGLONG inicio = GetTickCount64();
    while (GetTickCount64() - inicio < kPeriodoMs) {
        if (g_parar != 0) {
            return;
        }
        DWORD espera = static_cast<DWORD>(kPeriodoMs - (GetTickCount64() - inicio));
        if (espera > 50) {
            espera = 50;
        }
        if (WaitForSingleObject(proceso_dux, espera) == WAIT_OBJECT_0) {
            InterlockedExchange(&g_parar, 1);
            return;
        }
    }
}

} // namespace

int main(int argc, char** argv)
{
    if (argc < 2) {
        std::fprintf(stderr, "uso: fv-fps <pid_dux>\n");
        return 2;
    }
    char* fin = nullptr;
    unsigned long pid_dux = std::strtoul(argv[1], &fin, 10);
    if (fin == argv[1] || *fin != '\0' || pid_dux == 0) {
        std::fprintf(stderr, "fv-fps: PID de DUX invalido\n");
        return 2;
    }

    const DWORD pid_propio = GetCurrentProcessId();
    const DWORD pid_dux32 = static_cast<DWORD>(pid_dux);
    DWORD sesion_propia = 0;
    ProcessIdToSessionId(pid_propio, &sesion_propia);

    HANDLE proceso_dux = OpenProcess(SYNCHRONIZE, FALSE, pid_dux32);
    if (proceso_dux == nullptr) {
        std::fprintf(stderr, "fv-fps: no se pudo vigilar el proceso DUX %lu (error %lu)\n", pid_dux32, GetLastError());
        return 3;
    }
    if (WaitForSingleObject(proceso_dux, 0) == WAIT_OBJECT_0) {
        std::fprintf(stderr, "fv-fps: el proceso DUX %lu ya no existe\n", pid_dux32);
        CloseHandle(proceso_dux);
        return 3;
    }

    HANDLE hilo = CreateThread(nullptr, 0, hilo_stdin, nullptr, 0, nullptr);
    if (hilo != nullptr) {
        CloseHandle(hilo);
    }

    int codigo = 0;
    bool sdk_iniciado = false;
    bool sesion_creada = false;
    bool sesion_iniciada = false;
    FvSession sesion = nullptr;

    FvStatus estado = FvSDK_Initialize();
    if (estado != FV_SUCCESS) {
        std::fprintf(stderr, "fv-fps: FvSDK_Initialize fallo (0x%08X)\n", static_cast<unsigned>(estado));
        codigo = 4;
        goto limpieza;
    }
    sdk_iniciado = true;

    // El SDK devuelve FV_SDK_SESSION_IN_PROGRESS (0x14) cuando la sesion ya quedo iniciada
    // tras el trigger del servicio: es un resultado valido, no un error. Se reintenta la
    // creacion completa si el servicio aun no esta listo (FvSVC se arranca por trigger ETW).
    for (int intento = 0; intento < 12 && g_parar == 0; ++intento) {
        if (WaitForSingleObject(proceso_dux, 0) == WAIT_OBJECT_0) {
            InterlockedExchange(&g_parar, 1);
            break;
        }
        sesion = nullptr;
        estado = FvSDK_CreateSession(&sesion);
        if (estado == FV_SUCCESS) {
            sesion_creada = true;
            estado = FvSDK_StartSession(sesion);
            if (estado == FV_SUCCESS || estado == FV_SDK_SESSION_IN_PROGRESS) {
                sesion_iniciada = true;
                break;
            }
            FvSDK_DestroySession(sesion);
            sesion_creada = false;
        }
        Sleep(300);
    }
    if (!sesion_iniciada) {
        if (g_parar == 0) {
            std::fprintf(stderr, "fv-fps: no se pudo iniciar la sesion FrameView (ultimo estado 0x%08X)\n", static_cast<unsigned>(estado));
            codigo = 5;
        }
        goto limpieza;
    }

    {
        FvMetricType metricas[] = { eAvgFPS, eFPSLow, eFPS99, eRenderPresentLatency, eProcessName };
        estado = FvSDK_EnableMetrics(sesion, metricas, 5);
        if (estado != FV_SUCCESS) {
            std::fprintf(stderr, "fv-fps: FvSDK_EnableMetrics fallo (0x%08X)\n", static_cast<unsigned>(estado));
            codigo = 6;
            goto limpieza;
        }
    }

    if (!escribir_linea("ready\n") || std::fflush(stdout) != 0) {
        codigo = 7;
        goto limpieza;
    }

    while (g_parar == 0 && WaitForSingleObject(proceso_dux, 0) == WAIT_TIMEOUT) {
        estado = FvSDK_SampleData(sesion, FVSDK_SAMPLEDATA_DONOTWAIT);
        if (estado == FV_SUCCESS) {
            if (!emitir_muestra(sesion, pid_propio, pid_dux32, sesion_propia)) {
                break;
            }
        } else if (estado != FV_NO_DATA && estado != FV_MORE_DATA) {
            std::fprintf(stderr, "fv-fps: FvSDK_SampleData fallo (0x%08X)\n", static_cast<unsigned>(estado));
            codigo = 8;
            break;
        }
        esperar_periodo(proceso_dux);
    }

limpieza:
    if (sesion_iniciada) {
        FvStatus parada = FvSDK_StopSession(sesion);
        (void)parada;
    }
    if (sesion_creada) {
        FvSDK_DestroySession(sesion);
    }
    if (sdk_iniciado) {
        FvSDK_Shutdown();
    }
    CloseHandle(proceso_dux);
    return codigo;
}
