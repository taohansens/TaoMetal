# Etapa 16 — Telemetria de Silício (`CPUID`, PMU e Hierarquia L1 vs RAM)

**Arquivos principais:**
- `kernel/src/pmu.rs` (`cpu_brand_string`, `run_telemetry_probe`)
- `kernel/src/main.rs` (comando `pmu`)

---

## 1. O que a Telemetria de Silício mede?
1. **`CPUID` Completo**: Extrai o nome real do processador (`0x8000_0002..0x8000_0004`), versão da **PMU** (`0x0A`) e suporte a **Intel VT-x (`VMX`)** e **AVX**.
2. **Sonda de Hierarquia de Memória (`RDTSC`)**: Mede ao vivo em nanossegundos a diferença entre um **L1 Cache Hit** e um **Pointer-Chasing em RAM (salto de 4 KB por acesso em 4 MB)**.
3. **Contadores PMU de Hardware (`IA32_PERF_GLOBAL_CTRL`)**: Quando `pmu_version >= 2` (hardware físico ou `-cpu host`), programa os 4 contadores da CPU para medir **Instructions Retired**, **Core Cycles**, **IPC**, **LLC Cache Misses** e **Branch Mispredictions**!
