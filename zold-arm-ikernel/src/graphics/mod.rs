// SPDX-License-Identifier: GPL-3.0-or-later

//! Abstração gráfica (Vulkan → OpenGL ES → CPU fallback).
//! Backend gráfico selecionável (etapa 7 do MANUAL.md).
//! Não afirmar compatibilidade Metal sem implementação real.

/// Tipo de backend gráfico disponível.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GraphicsBackend {
    Vulkan,
    OpenGLES,
    CPU,
    #[default]
    None,
}

/// Resultado de uma operação gráfica.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphicsResult {
    Ok,
    Unsupported,
    DeviceLost,
    OutOfMemory,
    Error(String),
}

/// Capacidades do dispositivo para renderização.
#[derive(Debug, Clone)]
pub struct GraphicsCapabilities {
    pub vulkan_available: bool,
    pub opengl_es_available: bool,
    pub max_texture_size: u32,
    pub max_framebuffer_width: u32,
    pub max_framebuffer_height: u32,
}

/// Abstração do backend gráfico.
pub struct Graphics {
    backend: GraphicsBackend,
    capabilities: GraphicsCapabilities,
}

impl Graphics {
    pub fn new() -> Self {
        Self {
            backend: GraphicsBackend::None,
            capabilities: GraphicsCapabilities {
                vulkan_available: false,
                opengl_es_available: false,
                max_texture_size: 0,
                max_framebuffer_width: 0,
                max_framebuffer_height: 0,
            },
        }
    }

    pub fn backend(&self) -> GraphicsBackend {
        self.backend
    }

    pub fn capabilities(&self) -> &GraphicsCapabilities {
        &self.capabilities
    }

    /// Seleciona o melhor backend disponível, seguindo a ordem:
    /// Vulkan → OpenGL ES → CPU fallback.
    pub fn select_backend(&mut self, caps: GraphicsCapabilities) -> GraphicsBackend {
        self.capabilities = caps.clone();
        if caps.vulkan_available {
            self.backend = GraphicsBackend::Vulkan;
        } else if caps.opengl_es_available {
            self.backend = GraphicsBackend::OpenGLES;
        } else {
            self.backend = GraphicsBackend::CPU;
        }
        self.backend
    }

    /// Inicializa o backend selecionado. Retorna erro se não houver dispositivo.
    pub fn initialize(&mut self) -> GraphicsResult {
        match self.backend {
            GraphicsBackend::Vulkan => self.init_vulkan(),
            GraphicsBackend::OpenGLES => self.init_opengl_es(),
            GraphicsBackend::CPU => self.init_cpu(),
            GraphicsBackend::None => GraphicsResult::Unsupported,
        }
    }

    fn init_vulkan(&mut self) -> GraphicsResult {
        if !self.capabilities.vulkan_available {
            return GraphicsResult::Unsupported;
        }
        GraphicsResult::Ok
    }

    fn init_opengl_es(&mut self) -> GraphicsResult {
        if !self.capabilities.opengl_es_available {
            return GraphicsResult::Unsupported;
        }
        GraphicsResult::Ok
    }

    fn init_cpu(&mut self) -> GraphicsResult {
        GraphicsResult::Ok
    }

    /// Apresenta um frame ao display.
    pub fn present_frame(&self, _frame: &[u8]) -> GraphicsResult {
        match self.backend {
            GraphicsBackend::Vulkan => self.present_vulkan(_frame),
            GraphicsBackend::OpenGLES => self.present_opengl_es(_frame),
            GraphicsBackend::CPU => self.present_cpu(_frame),
            GraphicsBackend::None => GraphicsResult::Unsupported,
        }
    }

    fn present_vulkan(&self, _frame: &[u8]) -> GraphicsResult {
        GraphicsResult::Ok
    }

    fn present_opengl_es(&self, _frame: &[u8]) -> GraphicsResult {
        GraphicsResult::Ok
    }

    fn present_cpu(&self, _frame: &[u8]) -> GraphicsResult {
        GraphicsResult::Ok
    }

    /// Redimensiona o viewport.
    pub fn resize(&mut self, _width: u32, _height: u32) -> GraphicsResult {
        GraphicsResult::Ok
    }

    /// Indica se o backend suporta Metal (sempre false nesta implementação;
    /// compatibilidade Metal só será afirmada quando houver implementação real).
    pub fn supports_metal(&self) -> bool {
        false
    }
}

impl Default for Graphics {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_backend_is_none() {
        let g = Graphics::new();
        assert_eq!(g.backend(), GraphicsBackend::None);
        assert!(!g.supports_metal());
    }

    #[test]
    fn test_select_vulkan_when_available() {
        let mut g = Graphics::new();
        let caps = GraphicsCapabilities {
            vulkan_available: true,
            opengl_es_available: true,
            max_texture_size: 4096,
            max_framebuffer_width: 1920,
            max_framebuffer_height: 1080,
        };
        let backend = g.select_backend(caps);
        assert_eq!(backend, GraphicsBackend::Vulkan);
    }

    #[test]
    fn test_select_opengl_es_when_vulkan_unavailable() {
        let mut g = Graphics::new();
        let caps = GraphicsCapabilities {
            vulkan_available: false,
            opengl_es_available: true,
            max_texture_size: 2048,
            max_framebuffer_width: 1280,
            max_framebuffer_height: 720,
        };
        let backend = g.select_backend(caps);
        assert_eq!(backend, GraphicsBackend::OpenGLES);
    }

    #[test]
    fn test_select_cpu_fallback() {
        let mut g = Graphics::new();
        let caps = GraphicsCapabilities {
            vulkan_available: false,
            opengl_es_available: false,
            max_texture_size: 0,
            max_framebuffer_width: 0,
            max_framebuffer_height: 0,
        };
        let backend = g.select_backend(caps);
        assert_eq!(backend, GraphicsBackend::CPU);
    }

    #[test]
    fn test_initialize_returns_ok_for_cpu() {
        let mut g = Graphics::new();
        let caps = GraphicsCapabilities {
            vulkan_available: false,
            opengl_es_available: false,
            max_texture_size: 0,
            max_framebuffer_width: 0,
            max_framebuffer_height: 0,
        };
        g.select_backend(caps);
        assert_eq!(g.initialize(), GraphicsResult::Ok);
    }

    #[test]
    fn test_initialize_unsupported_when_none() {
        let mut g = Graphics::new();
        assert_eq!(g.initialize(), GraphicsResult::Unsupported);
    }

    #[test]
    fn test_supports_metal_always_false() {
        let mut g = Graphics::new();
        let caps = GraphicsCapabilities {
            vulkan_available: true,
            opengl_es_available: true,
            max_texture_size: 4096,
            max_framebuffer_width: 1920,
            max_framebuffer_height: 1080,
        };
        g.select_backend(caps);
        assert!(!g.supports_metal());
    }

    #[test]
    fn test_resize_returns_ok() {
        let mut g = Graphics::new();
        let caps = GraphicsCapabilities {
            vulkan_available: false,
            opengl_es_available: false,
            max_texture_size: 0,
            max_framebuffer_width: 0,
            max_framebuffer_height: 0,
        };
        g.select_backend(caps);
        assert_eq!(g.initialize(), GraphicsResult::Ok);
        assert_eq!(g.resize(1080, 1920), GraphicsResult::Ok);
    }
}
