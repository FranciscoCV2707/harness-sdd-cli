# Harness SDD CLI

Control local de Harness SDD y Roblox SDD en Rust. Ejecuta `cargo install --path .`.
Desde la carpeta de un proyecto, prueba `harness detect`, `harness board` o `harness status --json`.
Solo usa comandos de proyecto en copias de confianza. `detect` y `board` no ejecutan los scripts.
Para instalar desde un clon de confianza usa `harness init ../demo --source ./harness-ssd-template --dry-run` y revisa el destino. Quita `--dry-run` para continuar.
Abre `harness tui` para navegar tareas y acciones. Pulsa `l` para activar las lecturas nativas, `q` para salir.
Usa `cargo test` para las pruebas locales.

Usa `harness team doctor`, `team quota`, `team plan` y `team status`. Solo `team run --included` inicia agentes. Verifica antes las suscripciones y desactiva las recargas.

`harness resources` muestra la política nativa. Usa `--power eco` para una orden. `profile` consulta el ajuste persistente, que en SDD se refiere al rigor de las pruebas.

`harness skills search audio` busca en local. `skills list`, `skills verify` y `skills audit` delegan al adaptador. La instalación en SDD requiere una revisión explícita.

`harness usage` muestra recibos y cuotas. En Roblox, `harness budget` muestra el presupuesto de integraciones y `harness no-extras --cents 0` fija ambos límites a cero. No modifica las suscripciones.

`harness doctor`, `check`, `check --fresh` y `report` ejecutan los controles nativos. `git` y `ci` consultan Git y GitHub CLI. `publish` delega en el flujo interactivo de SDD sin empujar cambios.

`harness projects` busca en las carpetas hijas. `update --source RUTA` previsualiza cambios. Solo SDD admite `--apply`. Recupera con `recover TAREA` en SDD o `recover TICKET --stopped` en Roblox.
