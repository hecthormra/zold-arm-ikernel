// SPDX-License-Identifier: GPL-3.0-or-later

//! Monitoramento de recursos: RAM, CPU, GPU.
//! Etapa 9 do roadmap: medir consumo de recursos.

use std::sync::Arc;
use std::time::{Duration, Instant};

/// Métricas de memória.
#[derive(Debug, Clone, Default)]
pub struct MemoryMetrics {
    pub total_allocated: u64,
    pub peak_allocated: u64,
    pub current_allocated: u64,
    pub shared_arena_size: u64,
    pub shared_arena_used: u64,
}

/// Métricas de CPU.
#[derive(Debug, Clone, Default)]
pub struct CpuMetrics {
    pub total_cycles: u64,
    pub syscall_count: u64,
    pub trap_count: u64,
    pub context_switches: u64,
    pub last_sample_time: Option<Instant>,
}

/// Métricas de GPU.
#[derive(Debug, Clone, Default)]
pub struct GpuMetrics {
    pub frames_rendered: u64,
    pub frame_time_avg_ms: f64,
    pub frame_time_max_ms: f64,
    pub vram_used: u64,
    pub backend: super::graphics::GraphicsBackend,
}

/// Métricas do runtime (com Clone).
#[derive(Debug, Clone)]
pub struct MetricsCollector {
    pub memory: MemoryMetrics,
    pub cpu: CpuMetrics,
    pub gpu: GpuMetrics,
    start_time: Instant,
}

impl Default for MetricsCollector {
    fn default() -> Self {
        Self {
            memory: MemoryMetrics::default(),
            cpu: CpuMetrics::default(),
            gpu: GpuMetrics::default(),
            start_time: Instant::now(),
        }
    }
}

impl MetricsCollector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_allocation(&mut self, size: u64) {
        self.memory.current_allocated = self.memory.current_allocated.saturating_add(size);
        self.memory.total_allocated = self.memory.total_allocated.saturating_add(size);
        if self.memory.current_allocated > self.memory.peak_allocated {
            self.memory.peak_allocated = self.memory.current_allocated;
        }
    }

    pub fn record_deallocation(&mut self, size: u64) {
        self.memory.current_allocated = self.memory.current_allocated.saturating_sub(size);
    }

    pub fn set_shared_arena(&mut self, size: u64, used: u64) {
        self.memory.shared_arena_size = size;
        self.memory.shared_arena_used = used;
    }

    pub fn record_syscall(&mut self) {
        self.cpu.syscall_count = self.cpu.syscall_count.saturating_add(1);
    }

    pub fn record_trap(&mut self) {
        self.cpu.trap_count = self.cpu.trap_count.saturating_add(1);
    }

    pub fn record_context_switch(&mut self) {
        self.cpu.context_switches = self.cpu.context_switches.saturating_add(1);
    }

    pub fn record_frame(&mut self, frame_time: Duration) {
        self.gpu.frames_rendered = self.gpu.frames_rendered.saturating_add(1);
        let ms = frame_time.as_secs_f64() * 1000.0;
        let n = self.gpu.frames_rendered as f64;
        self.gpu.frame_time_avg_ms = ((n - 1.0) * self.gpu.frame_time_avg_ms + ms) / n;
        if ms > self.gpu.frame_time_max_ms {
            self.gpu.frame_time_max_ms = ms;
        }
    }

    pub fn set_gpu_backend(&mut self, backend: super::graphics::GraphicsBackend) {
        self.gpu.backend = backend;
    }

    pub fn set_vram_used(&mut self, vram: u64) {
        self.gpu.vram_used = vram;
    }

    pub fn memory(&self) -> &MemoryMetrics {
        &self.memory
    }

    pub fn cpu(&self) -> &CpuMetrics {
        &self.cpu
    }

    pub fn gpu(&self) -> &GpuMetrics {
        &self.gpu
    }

    pub fn trap_count(&self) -> u64 {
        self.cpu.trap_count
    }

    pub fn syscall_count(&self) -> u64 {
        self.cpu.syscall_count
    }

    pub fn memory_used_kb(&self) -> u64 {
        self.memory.current_allocated / 1024
    }

    pub fn uptime(&self) -> Duration {
        self.start_time.elapsed()
    }

    pub fn memory_summary(&self) -> String {
        format!(
            "Memória: atual={} KB, pico={} KB, total={} KB, arena={}/{} KB",
            self.memory.current_allocated / 1024,
            self.memory.peak_allocated / 1024,
            self.memory.total_allocated / 1024,
            self.memory.shared_arena_used / 1024,
            self.memory.shared_arena_size / 1024,
        )
    }

    pub fn cpu_summary(&self) -> String {
        let uptime = self.uptime().as_secs_f64();
        format!(
            "CPU: syscalls={}, traps={}, context_switches={}, syscalls/s={:.1}",
            self.cpu.syscall_count,
            self.cpu.trap_count,
            self.cpu.context_switches,
            self.cpu.syscall_count as f64 / uptime.max(1.0),
        )
    }

    pub fn gpu_summary(&self) -> String {
        format!(
            "GPU: frames={}, tempo médio={:.2}ms, tempo máx={:.2}ms, VRAM={} KB, backend={:?}",
            self.gpu.frames_rendered,
            self.gpu.frame_time_avg_ms,
            self.gpu.frame_time_max_ms,
            self.gpu.vram_used / 1024,
            self.gpu.backend,
        )
    }

    pub fn full_summary(&self) -> String {
        format!(
            "=== ZOLD ARM Métricas (uptime: {:.1}s) ===\n{}\n{}\n{}",
            self.uptime().as_secs_f64(),
            self.memory_summary(),
            self.cpu_summary(),
            self.gpu_summary(),
        )
    }
}

/// Wrapper thread-safe para métricas compartilhadas.
pub type SharedMetrics = Arc<parking_lot::RwLock<MetricsCollector>>;

pub fn create_shared_metrics() -> SharedMetrics {
    Arc::new(parking_lot::RwLock::new(MetricsCollector::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_memory_metrics() {
        let mut m = MetricsCollector::new();
        m.record_allocation(1024);
        m.record_allocation(2048);
        assert_eq!(m.memory.current_allocated, 3072);
        assert_eq!(m.memory.peak_allocated, 3072);
        m.record_deallocation(1024);
        assert_eq!(m.memory.current_allocated, 2048);
        assert_eq!(m.memory.peak_allocated, 3072); // pico não diminui
    }

    #[test]
    fn test_cpu_metrics() {
        let mut m = MetricsCollector::new();
        m.record_syscall();
        m.record_syscall();
        m.record_trap();
        m.record_context_switch();
        assert_eq!(m.cpu.syscall_count, 2);
        assert_eq!(m.cpu.trap_count, 1);
        assert_eq!(m.cpu.context_switches, 1);
    }

    #[test]
    fn test_gpu_metrics() {
        let mut m = MetricsCollector::new();
        m.record_frame(Duration::from_millis(16));
        m.record_frame(Duration::from_millis(17));
        assert_eq!(m.gpu.frames_rendered, 2);
        assert!((m.gpu.frame_time_avg_ms - 16.5).abs() < 0.01);
        assert!((m.gpu.frame_time_max_ms - 17.0).abs() < 0.01);
    }

    #[test]
    fn test_summaries() {
        let mut m = MetricsCollector::new();
        m.record_allocation(64 * 1024);
        m.record_syscall();
        m.record_trap();
        m.record_frame(Duration::from_millis(16));
        m.set_gpu_backend(crate::graphics::GraphicsBackend::Vulkan);

        let mem = m.memory_summary();
        let cpu = m.cpu_summary();
        let gpu = m.gpu_summary();

        assert!(mem.contains("64 KB"));
        assert!(cpu.contains("syscalls=1"));
        assert!(gpu.contains("Vulkan"));
    }
}