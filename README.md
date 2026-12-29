# Harness SDD CLI 2.0.0

Un ejecutable en Rust para consultar tareas, revisar recursos y operar desde una terminal proyectos de [Harness SDD](https://github.com/AlexisSM377/harness-ssd-template) y [Roblox SDD](https://github.com/FranciscoCV2707/roblox-sdd-harness). Incluye una interfaz de teclado con Ratatui y una CLI para scripts. Puedes conectar [Herdr](https://github.com/herdrdev/herdr) para supervisar agentes y [OpenFactory](https://github.com/AgentlyLabs/OpenFactory) para consultar métricas y auditorías. Ambos son opcionales.

**Empieza con `harness` dentro de un proyecto instalado.** La pantalla inicial solo lee el tablero local. En una tubería, el mismo comando imprime un resumen y termina. Para un editor o una automatización usa `harness board --json`.

## Instalación

Usa la versión estable actual de Rust con Cargo. Para instalar la CLI directamente desde GitHub ejecuta el siguiente comando.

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

## Supervisar proyectos con la versión 2.0.0

Si ya usas la 1.0.0, vuelve a instalar con Cargo y conserva tus proyectos. Los comandos de la versión anterior siguen disponibles. El arranque de equipo y la reanudación también revisan la declaración de cuota. El intervalo predeterminado de la TUI ahora es de 60 segundos. Para conservar la frecuencia anterior usa `--interval 15`.

```sh
harness -C ./proyectos fleet
harness -C ./proyectos/Faro tui --live --also ./proyectos/mi-app
harness -C ./proyectos/Faro inbox
harness -C ./proyectos/Faro route
harness -C ./proyectos/Faro history
```

- `fleet` lee los tableros de las carpetas hijas inmediatas y añade el resumen nocturno cuando existe. Un tablero ilegible queda marcado. No ejecuta código de los proyectos descubiertos.
- `--also` se puede repetir. Las rutas se resuelven desde donde lanzas la CLI. Pulsa **n** para cambiar de proyecto. Solo se actualiza la vista seleccionada y al cambiar se descartan las respuestas del proyecto anterior.
- `inbox` muestra preguntas, pausas, envíos inciertos, recibos pendientes y avisos del panel nativo. Añade `--session NOMBRE` para incluir los bloqueos detectados por Herdr.
- `route` propone asignaciones según prioridad, dependencias, especialidad, conflictos de archivos, disponibilidad declarada y límites observados. `route --native` filtra implementaciones y clientes que admite el modo nocturno. Ambos consultan el proyecto en modo de lectura. La propuesta puede cambiar al verificar permisos, clientes y reservas en el coordinador original.

### Herdr

Instala [Herdr 0.9.5](https://github.com/herdrdev/herdr/releases/tag/v0.9.5) en el entorno donde usas la CLI. Para observar una sesión existente, copia el nombre que devuelve `sessions`. En los ejemplos la sesión se llama `roblox`.

```sh
harness herdr sessions
harness herdr status --session roblox --json
harness tui --live --session roblox
harness herdr watch --session roblox --interval 60 --count 10
harness herdr focus w1:p1 --session roblox
```

En Linux, WSL2 y macOS, los eventos de agentes y paneles disparan una lectura nueva. La TUI agrupa ráfagas y mantiene una comprobación periódica. Tras una desconexión descarta datos obsoletos, vuelve a suscribirse y consulta el estado actual. Windows nativo y SSH usan consultas periódicas. `watch` emite JSON por línea, con `source` y, si falla la lectura, `stale: true`. Sin `--count` continúa hasta Ctrl+C.

`focus` vuelve a comprobar que el panel pertenece al proyecto. No escribe respuestas. El estado `done` de Herdr indica que el agente está disponible para otra entrada. La finalización de una tarea la determina el tablero. Reconectar el observador no restaura procesos perdidos en un reinicio.

Para una máquina ya configurada en Herdr usa el nombre del perfil SSH y la ruta absoluta del proyecto remoto. La sesión la elige el perfil. La ruta se utiliza para filtrar los agentes. Las tareas, las acciones y los informes de la TUI corresponden al proyecto local. No combines este modo con `--also`.

```sh
harness herdr status --machine taller --remote-root /srv/Faro --json
harness tui --live --machine taller --remote-root /srv/Faro
```

### OpenFactory

La exportación de estado y el registro funcionan con el binario de Rust. Para el resto instala Node.js 18+ y [OpenFactory 1.24.0](https://github.com/AgentlyLabs/OpenFactory/tree/7be3c9f2095957c8a55387253155bcef825470ca). Puedes utilizar un clon local indicando la ruta absoluta a `src/cli.mjs` en `HARNESS_OPENFACTORY_CLI`.

```sh
npm install -g @agentlylabs/openfactory@1.24.0
harness factory status --json
harness factory config
harness factory register faro
openfactory open --json
```

`config` enseña la configuración antes de registrarla. `register faro` crea `~/.openfactory/factories/faro.json` o usa `OPENFACTORY_HOME`. Conserva los registros existentes y guarda la ruta del ejecutable instalado. Si mueves el proyecto o el binario revisa esa ruta. El comando de estado lee archivos locales sin invocar OpenFactory ni el lanzador del proyecto. Exporta métricas en `facts`, tareas en `working` e intervenciones en `needs`. Omite descripciones, conversaciones y contenido de archivos.

| Orden | Qué consultar |
| --- | --- |
| `harness factory audit` | Criterios cubiertos y aspectos por revisar |
| `harness factory report --json` | Auditoría con historial |
| `harness factory pace` | Entregas, reparaciones y reversiones de los últimos siete días frente a la semana anterior |
| `harness factory usage --days 7 --json` | Conteos locales por cuenta. También admite 30 días |
| `harness factory accounts` | Límites observados mediante los clientes configurados. Puede consultar al proveedor |
| `harness factory watch --facts datos.json --json` | Comparación con los umbrales del proyecto. Conserva el código 1 ante una alerta |

Para probar un umbral, añade un objeto como el siguiente a la configuración de `.openfactory.json` y exporta `harness factory status --json > datos.json` en UTF-8. Las métricas disponibles son `tasks`, `done`, `spec-ready`, `working`, `needs` y, si hay una prueba nocturna registrada, `check-exit`.

```json
{
  "watch": {
    "needs": { "title": "Intervenciones", "max": 0, "why": "Revisar la bandeja antes de continuar" }
  }
}
```

La auditoría es orientativa y puede interpretar mal instrucciones en español. La CLI no invoca `openfactory run`. La creación de copias de trabajo, las aprobaciones y la ejecución pertenecen a SDD o Crew. El uso local y los recibos del proyecto pueden reflejar los mismos tokens. La CLI los presenta por separado. Los informes completos con `--json` pueden incluir identificadores de cuentas y rutas locales.

### Supervisión nocturna

Para registrar una muestra usa `harness night`. Para una jornada de aproximadamente 24 horas a una muestra por minuto, o para añadir controles en un proyecto de confianza, elige una de estas opciones.

```sh
harness night --cycles 1440 --interval 60
harness night --session roblox --cycles 1440 --interval 60 --audit --check
```

Cada ciclo emite una línea JSON. `--audit` consulta OpenFactory y `--check` ejecuta las pruebas nativas al inicio y cuando cambia el tablero o el commit. Los cambios locales que no modifican esas señales requieren una comprobación manual. Un error de prueba detiene el ciclo y conserva el código de salida. Una lectura interrumpida marca la muestra como obsoleta y se reintenta en el próximo ciclo si queda alguno. El proceso permanece en primer plano. Puedes dejarlo en un panel de Herdr.

Al iniciar trabajo se exigen lecturas de recursos válidas, CPU por debajo del 90 % o carga equivalente por núcleo, al menos 2 GiB libres de RAM y de disco, y capacidad nativa. Se proponen hasta dos plazas. Los procesos de pruebas y arranque reciben límites de uno a cuatro trabajos mediante `CARGO_BUILD_JOBS`, `RUST_TEST_THREADS`, `CMAKE_BUILD_PARALLEL_LEVEL` y `GOMAXPROCS`. Se conservan los topes previos más bajos. Estos ajustes dependen de que cada herramienta los respete. Si el panel de Roblox en macOS omite la RAM o la carga, puede observarse el proyecto y se pausa la ejecución adaptativa.

**Reparto opcional.** Tras comprobar las suscripciones, desactivar recargas, revisar `team quota`, `team plan` y `route --native`, se puede autorizar una implementación. Este ejemplo admite un único arranque durante la sesión.

```sh
harness night --cycles 480 --interval 60 --check --dispatch --included --max-starts 1
```

- Sin `--dispatch --included` el supervisor no lanza agentes. Ambos indicadores juntos autorizan el envío de contexto. Se vuelve a comprobar la cuota y los recursos antes de repartir. El tope predeterminado es un arranque por invocación, con un máximo configurable de 32 y uno por ciclo.
- SDD delega la tarea y el cliente seleccionados a `team start`. Roblox exige plan aplicado y aprobado, declaraciones manuales vigentes para Claude y Codex, y una vista previa de Crew que coincida con la tarea. Pide un trabajador con presupuesto nativo de 16 000 tokens. Crew elige el archivo al reservarlo. Evita ejecutar otros coordinadores en paralelo.
- `--session` añade la supervisión de bloqueos de esa sesión. El coordinador nativo conserva su propia selección de sesión. Si falta capacidad, hay avisos o no queda una implementación admisible, la última pausa produce salida 3. El supervisor no aprueba requisitos, integra cambios ni hace push.
- `history` conserva las últimas 1440 muestras, los contadores de actividad por agente y las reservas locales fuera del repositorio, en `~/.harness-sdd-cli` o `HARNESS_STATE_DIR`. Una muestra activa mide presencia, no productividad ni tiempo facturable. Los envíos se guardan antes de ejecutar. Si se corta el proceso, vuelve a iniciar la supervisión con la misma carpeta de estado. Una reserva incierta requiere conciliación manual y bloquea más envíos.
- Para retirar una reserva **local** comprueba primero `history`, `team status` y la recuperación nativa indicada más abajo. Solo después usa `harness history --clear nombre-de-tarea --reviewed`. Usa el nombre del tablero, no el ticket de Crew. Esto no detiene ni reenvía trabajos. El bloqueo local protege instancias que comparten la misma cuenta, raíz, adaptador y carpeta de estado.

## Manejo de la TUI

| Tecla | Acción |
| --- | --- |
| ↑ ↓ o k j | Elegir tarea o acción |
| Tab | Cambiar entre tareas y acciones |
| Intro | Abrir acciones o ver el comando que se va a ejecutar |
| b | Preparar el contexto de la tarea seleccionada, en Roblox para Codex y sin búsqueda externa |
| s o Esc | Confirmar o cancelar una orden pendiente |
| l | Activar o desactivar la consulta de datos del proyecto de confianza |
| r | Refrescar. El intervalo automático predeterminado es de 60 segundos |
| n | Cambiar al siguiente proyecto indicado con `--also` |
| i, h, p, y | En vivo, abrir intervenciones, Herdr, reparto o historial |
| g | En la vista Herdr, enfocar el primer panel bloqueado |
| f, d | En vivo, consultar auditoría o ritmo semanal de OpenFactory |
| u, a | En vivo, consultar uso local de siete días o pedir límites de cuentas |
| Re Pág / Av Pág | Desplazar el detalle |
| q o Ctrl+C | Salir de la pantalla |

`harness tui --live --interval 30` consulta el panel al entrar. Admite de 5 a 3600 segundos. Los informes bajo demanda se guardan en memoria cinco minutos. Pulsa `r` para repetir la consulta o Tab para volver al detalle. El panel nativo admite una lectura simultánea en segundo plano con tope de 4 MiB y 15 segundos para el proceso principal. Los informes de OpenFactory tienen un límite de 60 segundos, ampliado a 90 para cuentas y 180 para uso local. Una orden manual vuelve a la terminal normal para mostrar la salida y respetar preguntas del harness. La pantalla vuelve al pulsar Intro. Salir del panel de observación no detiene Herdr. Los comandos manuales en primer plano deben terminar antes de volver al panel.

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
4. `harness team run --included` inicia el reparto nativo. `night --dispatch --included` permite un reparto acotado. En Roblox abre antes la sesión de Herdr `roblox`. La ejecución real comparte contexto con los clientes seleccionados y puede consumir suscripciones. Para usar Crew declara por separado la cuota de Codex y de Claude. En SDD se exige al menos un cliente con cuota incluida y la plantilla valida la selección final.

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

Los tests de Rust usan directorios temporales, procesos simulados y el backend de pruebas de Ratatui. Necesitan Python. La prueba con `tui_pty.py` abre una terminal de prueba en Linux o WSL y comprueba que cancelar una orden no inicie scripts. La última comprueba ambos clones reales en Linux y macOS. En Windows usa el adaptador nativo de Roblox. No inicia agentes ni Studio. CI usa runners estándar en repositorios públicos y omite su ejecución automática en privados. No publica binarios ni crea versiones de GitHub.

Linux también valida los dos sentidos del intercambio con OpenFactory y la suscripción a una sesión aislada de Herdr. Para repetir esas pruebas desde un clon local con ambos programas disponibles usa los siguientes comandos.

```sh
python3 tests/factory_live.py target/debug/harness ../OpenFactory/src/cli.mjs
python3 tests/herdr_live.py target/debug/harness "$(command -v herdr)"
```

La prueba de Herdr usa un directorio temporal, inicia y reinicia su propio servidor sin agentes. Los envíos, las cuentas y los perfiles SSH se verifican con dobles de prueba. La prueba de retención simula 1441 muestras sin esperar un día real.

La integración toma como referencia [SDD fd8b8ac](https://github.com/AlexisSM377/harness-ssd-template/commit/fd8b8ac04d90b9ff19d1b8a7df01c5d9798c19b7) y [Roblox 22.0.0, 1294212](https://github.com/FranciscoCV2707/roblox-sdd-harness/commit/1294212ee7ce0515e3ea469af25d2651acd42bf8). Consulta el [historial por versión](CHANGELOG.md).
