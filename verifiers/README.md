# Verifiers (ad-hoc)

Scripts de verificacion ad-hoc por version. Cada uno arranca el binario con un
entorno aislado (rclone.conf temporal + socket temporal) y valida comportamiento
especifico.

| version        | script           | status      |
| -------------- | ---------------- | ----------- |
| v0.1           | `v0.1.sh`        | PASS=13/FAIL=0 |

## Como correr uno

```sh
./verifiers/v0.1.sh
```

El script es autodepurable: compila si el binario no existe, deja un `rclone.conf`
de prueba en `/tmp/hermes-yazi-rclone.conf.*` para inspeccion si falla, y
arranca/mata su propio daemon.
