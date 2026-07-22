# Vision

> Documento canonico. La copia autoritativa vive en
> [`yazi-rclone-vision.md`](../yazi-rclone-vision.md) del repo root.

Se mantiene una copia acá por consistencia con la estructura `docs/`
recomendada en la propia vision. Ver archivo original para el detalle completo.

## Resumen ejecutivo

**yazi-rclone** integra Yazi + rclone para administrar almacenamiento en la nube
desde la terminal, con experiencia nativa y rendimiento de Yazi.

## Filosofia

- Rendimiento por encima de todo.
- Arquitectura limpia y desacoplada.
- Codigo mantenible.
- Documentacion desde el primer dia.
- Diseno pensado para la comunidad Open Source.

## Arquitectura (2 procesos)

- **Plugin Lua** — UI, atajos, iconos, paneles, IPC.
- **Daemon Rust** — todo lo pesado: rclone, cache, cola, sync.
