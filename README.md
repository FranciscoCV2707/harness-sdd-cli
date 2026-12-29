# Harness SDD CLI

Un ejecutable en Rust para consultar tareas, revisar recursos y operar desde una terminal proyectos de [Harness SDD](https://github.com/AlexisSM377/harness-ssd-template) y [Roblox SDD](https://github.com/FranciscoCV2707/roblox-sdd-harness). Incluye una interfaz de teclado con Ratatui y una CLI para scripts.

**Empieza con `harness` dentro de un proyecto instalado.** La pantalla inicial solo lee el tablero local. En una tubería, el mismo comando imprime un resumen y termina. Para un editor o una automatización usa `harness board --json`.

## Instalación

Instala Rust estable con Cargo. Para instalar la CLI directamente desde GitHub ejecuta el siguiente comando.

```sh
cargo install --git https://github.com/FranciscoCV2707/harness-sdd-cli.git --branch main --locked -j 2
```

Para compilar desde una copia local y comprobar las pruebas usa estos comandos.

```sh
cargo test --locked --all-targets
cargo install --locked --path .
harness --version
harness --help
```

La primera compilación descarga dependencias de crates.io. El ejecutable se instala en el directorio de binarios de Cargo. Si otro programa ya se llama `harness`, prueba primero `cargo run -- --help` y revisa el PATH. Para un equipo con poca RAM limita la compilación con `cargo install --locked --path . -j 2`.

| Entorno | Dependencias del proyecto |
| --- | --- |
| SDD general | Bash, Python 3.9+, Git y el harness instalado. Linux, macOS o WSL2 |
| Roblox | Python 3.10+ y el repositorio o juego generado. En Windows usa `python` y en Unix `python3` |
| Pruebas de juego | Según el proyecto se necesitan Rojo, Luau, Lune u otras herramientas de `harness setup` |
| GitHub y agentes | GitHub CLI para `ci`. Herdr y clientes configurados para rondas reales |

Instala la CLI **dentro de WSL2** si la usarás con SDD desde Windows. El adaptador Roblox admite Windows nativo. No hace falta instalar el otro harness.

## Primer proyecto

Desde una carpeta que contiene los clones de confianza, revisa el destino antes de instalar.

```sh
harness init mi-app --source ./harness-ssd-template --dry-run
harness init mi-app --source ./harness-ssd-template
harness -C mi-app doctor
harness -C mi-app hooks
harness -C mi-app
```

Si no hay repositorio Git en el destino, la instalación SDD lo inicializa. El asistente nativo pregunta el perfil y las opciones de la plantilla. Si ya existe historial en la rama principal, usa `harness branch` **antes** de confirmar los archivos. Si el repositorio está vacío, revisa y crea el primer commit antes de abrir la rama. La CLI deja la selección de archivos y el commit en tus manos. `--yes` acepta la instalación sin cuestionario. `harness setup` detecta comandos del proyecto y pide permiso para probarlos.

Para comenzar un juego en una carpeta nueva usa una sola de estas opciones.

```sh
harness init MiJuego --source ./roblox-sdd-harness --name "Mi juego"
harness init Faro --source ./roblox-sdd-harness --plan ./roblox-sdd-harness/examples/plans/cooperativo.json
harness -C Faro plan
harness -C Faro brief RBX-001 --agent codex
harness -C Faro tui --live
```

El primer diseño en blanco puede fallar la validación mientras falten decisiones. La cobertura del plan es distinta del progreso del juego. Para preparar las herramientas del proyecto usa `harness -C Faro setup`, que requiere red. `harness -C Faro compare --seed 42` compara arenas locales de ejemplo.

## Manejo de la TUI

| Tecla | Acción |
| --- | --- |
| ↑ ↓ o k j | Elegir tarea o acción |
| Tab | Cambiar entre tareas y acciones |
| Intro | Abrir acciones o ver el comando que se va a ejecutar |
| b | Preparar el contexto de la tarea seleccionada, en Roblox para Codex y sin búsqueda externa |
| s o Esc | Confirmar o cancelar una orden pendiente |
| l | Activar o desactivar la consulta de datos del proyecto de confianza |
| r | Refrescar. El intervalo automático predeterminado es de 15 segundos |
| Re Pág / Av Pág | Desplazar el detalle |
| q o Ctrl+C | Salir de la pantalla |

`harness tui --live --interval 30` consulta el panel al entrar. Admite de 5 a 3600 segundos. Las consultas de estado se ejecutan de una en una en segundo plano, con un límite de 4 MiB y 15 segundos para el proceso principal. Una orden manual vuelve a la terminal normal para mostrar la salida y respetar preguntas del harness. La pantalla vuelve al pulsar Intro. Salir del panel de observación no detiene Herdr. Los comandos manuales en primer plano deben terminar antes de volver al panel.

## Referencia rápida

Usa `-C RUTA` para elegir proyecto. Las rutas relativas de instalación y actualización parten de esa carpeta. `projects` enumera los proyectos instalados en las carpetas hijas. `detect` busca la raíz sin cruzar un límite de Git. En proyectos con ambos lanzadores prioriza Roblox. `--kind sdd` y `--kind roblox` eligen un adaptador de forma explícita.

| Orden después de `harness` | SDD | Roblox |
| --- | --- | --- |
| `board --json` | Tareas locales | Tareas locales |
| `status --json` | Objeto de equipo | Lista de tareas |
| `snapshot` | Estado JSON esquema 1 | Panel JSON de recursos, plan y agentes |
| `plan` | Dependencias y conflictos | Validación del diseño |
| `doctor` | Herramientas, equipo y skills | Perfiles de diagnóstico, en JSON |
| `team doctor`, `team status` | Disponibilidad y sesiones | Diagnóstico y reservas de crew |
| `team plan` | Trabajo admisible | Simulación de reparto. Con ID consulta el plan manual |
| `resources` | Plazas y recursos compartidos | Ajustes de rendimiento. El panel muestra el hardware |
| `profile` | Rigor de pruebas | Perfil persistente de rendimiento |
| `skills list`, `skills search audio` | Catálogo y búsqueda en SKILL.md | Guías y selector sin red |
| `skills audit`, `skills verify` | Contexto e integridad | Auditoría local |
| `usage`, `budget` | Recibos y cuotas | Recibos del equipo y presupuesto de integraciones |
| `check`, `check --fresh` | Comprobación habitual o completa | check o verify |
| `report` | Tiempos y fallos | Historial de rendimiento |
| `git`, `ci` | Rama y cinco ejecuciones de Actions | Igual si hay un repositorio configurado |

**Perfiles.** `harness --power eco check` limita esta invocación. También admite `auto`, `balanced` y `performance`. La configuración explícita del proyecto SDD puede prevalecer. Para cambiar el rigor de SDD usa `profile eco|lite|standard|full`. En Roblox, `profile auto|ultraeco|eco|balanceado|rendimiento` cambia el rendimiento.

**Skills.** En SDD revisa `skills sync` antes de `skills sync --apply`. Para una guía local usa `skills add-local NOMBRE`. Para instalar desde una URL HTTPS se exige la revisión completa, la subcarpeta y `--reviewed` tras verificar contenido y licencia. En Roblox, `skills pack NOMBRE ALIAS` prepara una copia para Assistant. No instala dentro de Studio.

## Costos y control de agentes

El programa no necesita cuentas ni claves propias. La vista local no abre agentes. Al invocar el harness se solicita la política de suscripción y se quitan del proceso hijo diversas variables conocidas de proveedores. Los scripts del proyecto se ejecutan con los permisos del usuario. Usa únicamente copias de confianza. Esto no es un aislamiento del sistema ni controla la facturación del proveedor.

1. Consulta `harness team doctor`, `harness team quota` y `harness team plan`. En SDD prepara el equipo con `harness team propose` y revisa la aprobación en `.claude/agent-team.md`.
2. Comprueba la cobertura de tus cuentas, desactiva recargas y cobros por exceso. Si no hay certeza, mantén la vista previa. La falta de recibos indica consumo desconocido.
3. Para registrar treinta minutos **ya comprobados** usa `harness team declare codex 30`. La declaración local no compra ni verifica saldo. En SDD puede afectar a otros proyectos del mismo usuario.
4. Solo `harness team run --included` inicia el reparto real. En Roblox abre antes la sesión de Herdr `roblox`. La ejecución real comparte contexto con los clientes seleccionados y puede consumir suscripciones.

`harness no-extras --cents 0` fija en cero los límites de integraciones comerciales de Roblox. Si ya hay suscripciones registradas, usa como total mensual los centavos USD correspondientes. El máximo para extras seguirá en cero. La CLI no solicita generación a proveedores comerciales. Las aprobaciones de requisitos y de paso a la rama principal permanecen en sus flujos originales.

## Recuperación y mantenimiento

- En SDD usa `team status` y `recover TAREA` para conciliar un envío dudoso. `stop TAREA` conserva la copia y `resume TAREA --included` vuelve a iniciar una tarea detenida. Para integrar localmente usa `publish`. El push sigue siendo manual.
- En Roblox revisa `team status` y confirma que el proceso se detuvo antes de `recover TICKET --stopped`. La recuperación no reenvía la solicitud.
- `update --source RUTA` muestra el cambio previsto. SDD necesita historial completo de la plantilla para fusionar. `--apply` requiere un árbol limpio. Revisa cualquier archivo `.harness-new`. Para Roblox se comparan el lanzador y las herramientas con Git. Crea una copia nueva para migrar, conserva las fuentes y revisa los cambios a mano.
- Las órdenes delegadas conservan los códigos de salida. En SDD, 3 puede requerir intervención y 75 indica pausa por recursos. Una respuesta incompleta no equivale a una verificación aprobada.

## Pruebas

```sh
cargo test --locked --all-targets
cargo clippy --locked --all-targets
cargo build --locked --bin harness
python3 tests/tui_pty.py target/debug/harness
python3 tests/contracts.py target/debug/harness ../harness-ssd-template ../roblox-sdd-harness
```

Los tests de Rust usan directorios temporales, procesos simulados y el backend de pruebas de Ratatui. Necesitan Python. La penúltima orden abre una terminal de prueba en Linux o WSL y comprueba que cancelar una orden no inicie scripts. La última comprueba ambos clones reales en Linux y macOS. En Windows usa el adaptador nativo de Roblox. No inicia agentes ni Studio. CI usa runners estándar en repositorios públicos y omite su ejecución automática en privados. No publica binarios ni crea versiones de GitHub.

La integración toma como referencia [SDD fd8b8ac](https://github.com/AlexisSM377/harness-ssd-template/commit/fd8b8ac04d90b9ff19d1b8a7df01c5d9798c19b7) y [Roblox 22.0.0, 1294212](https://github.com/FranciscoCV2707/roblox-sdd-harness/commit/1294212ee7ce0515e3ea469af25d2651acd42bf8). Consulta el [historial por versión](CHANGELOG.md).
