# yazi-rclone

## Visión del Proyecto

**yazi-rclone** es un proyecto Open Source cuyo objetivo es integrar
**Yazi File Manager** con **rclone**, ofreciendo una experiencia nativa
para administrar almacenamiento en la nube desde la terminal.

El proyecto busca que los usuarios puedan navegar, descargar,
sincronizar y administrar archivos remotos como si fueran parte del
sistema de archivos local, manteniendo el rendimiento característico de
Yazi.

------------------------------------------------------------------------

# Objetivos

-   Integración transparente con Yazi.
-   Detección automática de remotos de rclone.
-   Estado visual de archivos locales y remotos.
-   Descarga bajo demanda.
-   Caché inteligente.
-   Barra de progreso para transferencias.
-   Arquitectura modular y escalable.
-   Alto rendimiento y operaciones asíncronas.

------------------------------------------------------------------------

# Arquitectura

## Plugin (Lua)

Responsabilidades:

-   Interfaz de usuario.
-   Atajos de teclado.
-   Iconos.
-   Paneles de información.
-   Comunicación con el daemon.

El plugin nunca ejecutará operaciones pesadas.

## Daemon (Rust)

Responsabilidades:

-   Comunicación con rclone.
-   Descargas y subidas.
-   Caché.
-   Cola de transferencias.
-   Sincronización.
-   Estado de archivos.
-   API IPC.

Toda la lógica pesada residirá en este proceso.

------------------------------------------------------------------------

# Tecnologías

## Backend

-   Rust
-   Tokio
-   Serde
-   TOML
-   Anyhow
-   ThisError
-   Tracing

## Frontend

-   Lua
-   API oficial de Plugins de Yazi

## Comunicación

-   Unix Domain Socket (Linux/macOS)
-   Named Pipes (Windows, futuro)

## Backend Cloud

-   rclone CLI
-   rclone RC API

------------------------------------------------------------------------

# Funcionalidades

## Descubrimiento automático

El sistema detectará automáticamente:

-   rclone instalado.
-   Versión.
-   Remotos configurados.
-   Archivo `rclone.conf`.

No requerirá configuración adicional.

## Navegación

Ejemplo:

``` text
☁ OneDrive
☁ Google Drive
☁ NAS
☁ Dropbox
```

## Estado de archivos

-   ☁ Solo remoto
-   [x] Disponible localmente
-   ⬇ Descargando
-   ⬆ Subiendo
-   🔄 Sincronizando
-   ⚠ Error

## Descarga bajo demanda

Cuando un archivo remoto sea abierto:

1.  Verificar caché.
2.  Descargar si es necesario.
3.  Mostrar progreso.
4.  Abrir automáticamente.

## Caché inteligente

Características:

-   Tamaño máximo configurable.
-   Política LRU.
-   Limpieza automática.
-   Persistencia entre sesiones.

## Barra de progreso

``` text
██████████░░░░░░░

56 %

2.8 GB / 5.1 GB

ETA 00:31
```

## Cola de transferencias

``` text
⬇ Descargas
⬆ Subidas
Pendientes
Finalizadas
Errores
```

## Panel de información

Mostrará:

-   Proveedor.
-   Estado.
-   Tamaño.
-   Checksum.
-   Fecha de modificación.
-   Ruta remota.

## Comando Doctor

``` bash
yazi-rclone doctor
```

Comprobaciones:

-   rclone instalado.
-   Versión compatible.
-   Remotos.
-   Caché.
-   Socket IPC.
-   API RC.
-   Permisos.
-   Conectividad.

------------------------------------------------------------------------

# Configuración

Ejemplo:

``` toml
cache_dir = "~/.cache/yazi-rclone"
max_cache_size = "50GB"
parallel_downloads = 4
notifications = true
icons = true
```

------------------------------------------------------------------------

# Compatibilidad

Debe funcionar con cualquier remoto soportado por rclone:

-   OneDrive
-   Google Drive
-   Dropbox
-   Mega
-   Proton Drive
-   Amazon S3
-   Azure Blob
-   Backblaze B2
-   WebDAV
-   FTP
-   SFTP
-   SMB
-   NAS

------------------------------------------------------------------------

# Requisitos No Funcionales

## Rendimiento

-   Nunca bloquear Yazi.
-   Operaciones asíncronas.
-   Respuesta inmediata al navegar.

## Escalabilidad

Arquitectura modular.

## Portabilidad

-   Linux (objetivo principal)
-   macOS
-   Windows

## Calidad

-   GitHub Actions
-   rustfmt
-   Clippy
-   Tests
-   Benchmarks
-   CHANGELOG
-   CONTRIBUTING
-   CODE_OF_CONDUCT

------------------------------------------------------------------------

# Roadmap

## v0.1

-   Bootstrap.
-   Detectar rclone.
-   Detectar remotos.
-   Mostrar iconos.

## v0.2

-   Navegación remota.

## v0.3

-   Descargas.

## v0.4

-   Barra de progreso.

## v0.5

-   Caché inteligente.

## v0.6

-   Subidas.

## v0.7

-   Sincronización.

## v1.0

-   Publicación oficial.

------------------------------------------------------------------------

# Filosofía

-   Rendimiento por encima de todo.
-   Arquitectura limpia y desacoplada.
-   Código mantenible.
-   Documentación desde el primer día.
-   Diseño pensado para la comunidad Open Source.

------------------------------------------------------------------------

# Documentación recomendada

``` text
docs/
├── vision.md
├── architecture.md
├── roadmap.md
├── api.md
├── contributing.md
└── adr/
```
