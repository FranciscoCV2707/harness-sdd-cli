# Harness SDD CLI 4.0.0

**Crea el plan con una IA y reparte el trabajo entre hasta cuatro.** Usa Codex, Claude Code, Antigravity CLI y OpenCode Go con SDD o Roblox SDD. Revisa el lote una vez y sigue el progreso desde la terminal en Windows nativo, Linux o macOS.

**Si vienes de 3.2.0**, ejecuta `harness upgrade --apply`, entra en tu proyecto y abre [`harness auto`](#trabajar-en-paralelo-con-tus-ia). Primero revisa [cuentas, cuotas y gastos adicionales](docs/cuotas.md). Si aún no tienes proyecto, empieza con `harness start`.

[Descargar para Windows x64](https://github.com/FranciscoCV2707/harness-sdd-cli/releases/download/v4.0.0/harness-windows-x86_64.exe) · [Linux y macOS](#instalar-en-linux-wsl2-y-macos) · [Guía con un ejemplo completo](docs/planes.md) · [Referencia rápida](#referencia-rápida)

## Instalar en Windows

**Si ya tienes el comando `harness`**, abre PowerShell y escribe lo siguiente.

```powershell
harness upgrade --apply
harness --version
harness start
```

Comprueba que aparezca `4.0.0`. Actualizar la CLI conserva las plantillas de tus proyectos. Si descargaste un ejecutable suelto, usa el nuevo archivo o el instalador de abajo.

**Si es tu primera vez**, descarga [harness-windows-x86_64.exe](https://github.com/FranciscoCV2707/harness-sdd-cli/releases/download/v4.0.0/harness-windows-x86_64.exe). Guárdalo en una carpeta de trabajo, ábrelo y elige **Empezar con una idea**. No necesitas WSL2, Rust, OpenFactory ni Herdr para abrir el programa.

![Inicio de Harness con la opción para empezar desde cero](docs/inicio.svg)

Para instalar el comando `harness` en tu cuenta de Windows, puedes [revisar el instalador](install.ps1) y ejecutar estas líneas en PowerShell.

```powershell
$script = Invoke-RestMethod https://raw.githubusercontent.com/FranciscoCV2707/harness-sdd-cli/v4.0.0/install.ps1
& ([scriptblock]::Create($script))
harness start
```

## Tu primer proyecto, paso a paso

Imagina que quieres hacer un juego de cocina para dos personas. Solo necesitas seguir este recorrido. Usa las flechas y **Intro** para elegir. Cuando veas `[s/N]`, escribe **s** e Intro para aceptar. Intro solo cancela esa decisión.

1. **Elige una IA.** Si ya usas Codex, elígelo e inicia sesión con ChatGPT en el cliente oficial. Si falta el programa, en Windows x64 puedes aceptar instalarlo con WinGet o seguir el enlace oficial. Si WinGet te pide reabrir la terminal, repite `harness start`. Para conocer el flujo sin usar cuota, elige **Seguir sin IA** y acepta el ejemplo.
2. **Crea la carpeta.** Elige **Roblox** y escribe una ruta nueva como `MiCocina`. Para una aplicación elige Web, Escritorio, Móvil o Rust. **Personalizado** empieza con SDD vacío. Revisa el destino y las herramientas propuestas. Puedes planear aunque aplaces las descargas de compiladores.
3. **Habla con tu IA.** Escribe tu idea o pulsa Intro para explicarla durante la conversación. Confirma que tienes cuota incluida. Se abre el cliente en esa terminal. Puedes hacerle preguntas y corregir el alcance antes de continuar.
4. **Recoge el plan.** Cuando estés conforme, dile **«Guarda el plan»**. Espera a que escriba `PLAN.harness.json` y sal del cliente con su opción de salir. Mantén abierta la terminal. Harness lee el archivo y te muestra tareas, dependencias y pruebas. No tienes que copiar la conversación ni redactar JSON.
5. **Revisa y aplica.** Acepta solo las tareas que quieres incorporar como pendientes. Si necesitas cambios, cancela y vuelve a **Planear con IA**. En Roblox hay una decisión adicional para aprobar el diseño del juego. Puedes aplazarla sin perder el plan.
6. **Elige cómo trabajar.** Para repartir entre tus cuentas, escribe **a** y sigue [Trabajo en paralelo](#trabajar-en-paralelo-con-tus-ia). Si prefieres una sola IA, escribe **s** para abrir la primera tarea o pulsa **P** (Mayús + p) en el tablero y confirma con **s**. Elige **Trabajar en una tarea → Definir**. Esta vez la IA entra en tu proyecto real para preparar los requisitos y las pruebas. Las aprobaciones son tuyas.
7. **Si elegiste una sola IA, autoriza y prueba.** Desde **P → Revisar especificación** lee los documentos. Si estás de acuerdo, completa la aprobación y la fecha en tu editor. En Windows se ofrece el Bloc de notas. Escribe la frase que muestra la CLI. Vuelve a **Trabajar en una tarea → Programar** y después a **Verificar resultado**. La [guía de decisiones y pruebas](docs/planes.md) explica cada archivo.

Puedes empezar la conversación con este mensaje.

> Quiero crear un juego cooperativo de cocina para dos personas en Roblox. Una prepara los pedidos y la otra atiende las mesas. Quiero una partida de cinco minutos. Pregúntame lo que falta y propón tres etapas con una prueba por etapa. Todavía no programes.

**Para continuar mañana**, abre **Abrir proyecto** y selecciona `MiCocina`, o usa `harness -C .\MiCocina start` desde su carpeta contenedora. Si ya estás en la carpeta del proyecto, basta con `harness start`. El asistente sugiere el paso siguiente a partir de los archivos y las tareas. Para otro proyecto, empieza en una carpeta que esté fuera del anterior.

### Qué cuenta elegir

| Si ya usas | Elige en Harness | Qué revisar |
| --- | --- | --- |
| ChatGPT | Codex | Inicia sesión con ChatGPT. El asistente rechaza el acceso por clave de API |
| Claude | Claude Code | Inicia sesión con Claude.ai y comprueba la cuota y el uso adicional |
| Google | Antigravity CLI | Usa tu cuenta personal en `agy` y comprueba el modelo y la cuota disponibles |
| OpenCode Go | OpenCode Go | Conecta Go en el cliente, elige un modelo `opencode-go/` incluido y desactiva el uso de saldo y las recargas |

**No necesitas configurar cuatro cuentas.** Puedes cambiar de cliente desde el asistente. Compartirás el plan que autorices. Las conversaciones quedan en cada cliente. `harness ai` te permite elegir una cuenta por separado y `harness ai --json` solo detecta instalaciones.

Harness no compra créditos ni requiere otra suscripción. El cliente de IA puede consumir cuota y tener opciones de cobro propias. Confirma que el modelo está incluido y desactiva el gasto adicional en tu cuenta antes de aceptar. La CLI comprueba la sesión, sin acceso al saldo ni al contrato de facturación. No pegues contraseñas ni claves en el encargo.

La planificación empieza en una carpeta temporal con tu idea y las instrucciones de formato. Harness solicita permiso antes de incluir un plan anterior y solo recoge la propuesta. Esto **no aísla los permisos del cliente**. Revisa sus solicitudes de acceso y evita información confidencial. Al abrir una tarea individual con P, el cliente trabaja directamente en tu carpeta. Con A utiliza una copia Git. Confirma únicamente en proyectos de confianza.

## Trabajar en paralelo con tus IA

**Si ya tienes un plan aplicado**, entra en la carpeta de tu proyecto y ejecuta `harness auto`. También puedes pulsar **A** en el tablero. Si empiezas desde cero, usa `harness start`, conversa con una IA, pídele **«Guarda el plan»**, sal del cliente y revisa las tareas. Cuando te pregunte cómo continuar, escribe **a**.

![Menú de trabajo en paralelo con las instrucciones de cada paso](docs/paralelo.svg)

### Antes de iniciar

1. Abre `harness ai` y comprueba el acceso en cada cliente que quieras usar. Puedes planear con una sola IA. Para que el equipo integre código automáticamente necesita una segunda IA que pueda revisarlo.
2. Desactiva recargas, uso de saldo, créditos de respaldo y consumo adicional en las cuentas. Elige solo modelos incluidos. Si no puedes desactivar los extras, deja fuera esa cuenta. **Harness no controla tu factura**. Una solicitud puede cruzar el límite de tu proveedor incluso si había cuota al iniciarla.
3. Sigue la [guía de cuotas de las cuatro cuentas](docs/cuotas.md). Codex y Antigravity consultan sus clientes. Claude necesita una lectura reciente de `statusLine`. Go necesita la consulta de uso del mismo espacio de trabajo o una captura reciente por entrada estándar. Elige en `/models` un identificador de tu plan `opencode-go/`. No envíes claves al chat ni las guardes en el proyecto.

### Qué hacer en el menú A

| Paso | Tu decisión | Qué hace Harness |
| --- | --- | --- |
| 1. Elegir mis cuentas | Selecciona `codex,claude,agy,opencode` o un subconjunto. Confirma que verificaste los gastos. | Guarda el permiso para este proyecto durante un máximo de 24 horas. |
| 2. Comprobar las cuotas | Revisa las cuentas activas. | Muestra el porcentaje restante de la ventana más restrictiva. Si desconoce la cuota, deja ese cliente en pausa. |
| 3. Preparar la base local | Confirma las decisiones y revisa los archivos que se guardarán. | Prepara una rama de trabajo y un punto de partida en Git. Usa tu identidad de Git. No publica nada. |
| 4. Pedir borradores | Úsalo cuando falten especificaciones completas. | Pide requisitos, diseño, pasos y trazabilidad en paralelo. Roblox suele generarlos al aplicar el plan. Conserva los que ya existen. |
| 5. Aprobar el lote | Lee los documentos, las pruebas y los archivos permitidos. Si aceptas, escribe la frase y la fecha que pide la terminal. | Registra tu autorización para el conjunto revisado. Te ofrece guardarlo, ver el reparto e iniciar la ejecución. |
| 6. Ver reparto previsto | Consulta qué podría comenzar ahora y qué debe esperar. | Lee los recursos y las cuotas sin enviar encargos a un modelo. |
| 7. Iniciar en paralelo | Confirma el inicio si no lo hiciste al aprobar. Deja abierta la terminal. | Reparte, revisa, prueba e integra en una rama local. Continúa con las tareas que se desbloquean. |

**La aprobación del plan y la del lote tienen propósitos distintos.** La primera define lo que quieres construir. La segunda autoriza a las IA a editar los archivos que acabas de revisar. Puedes aprobar todas las especificaciones juntas. Un cambio de alcance invalida el permiso correspondiente. Si eliges solo una parte, ese lote sustituye el permiso anterior. [Detalles y requisitos de firma](docs/aprobacion.md).

**Para SDD**, completa las decisiones de producto, tecnología y diseño visual. Define una prueba real en `TEST_CMD` de `init.config.sh` antes de aprobar. El paso 3 ofrece configurarla para los ejemplos de Web, Móvil, Escritorio y Rust. En proyectos personalizados configura tu propia suite. La plantilla admite normalmente tres plazas. Con cuatro cuentas, el paso 3 ofrece preparar cuatro si falta el perfil. Si ya existe, revisa `max_parallel` en `.claude/agent-team.md`. El perfil y la capacidad del equipo pueden seguir limitando el reparto.

**Para Roblox SDD 25**, aprueba también el diseño del juego y prepara las herramientas con `harness setup`. Cada tarea Luau puede tener sus pruebas en `tests/luau/<tarea>.luau`. El coordinador conecta los casos al ejecutor y registra sus identificadores al integrar. Comprueba el informe TAP y la compilación. Las pruebas de Studio y multijugador que requieren a una persona quedan pendientes. No se publica el juego.

### Ejemplo del reparto

Si tu plan tiene cuatro tareas independientes para **inventario, interfaz, partida y guardado**, y las cuatro cuentas tienen suficiente cuota, cada una puede trabajar en su copia al mismo tiempo. Una quinta tarea que necesite inventario y partida espera a que las dos terminen. Si dos tareas necesitan el mismo archivo, avanzan por turnos.

- La prioridad va de P0 a P3. Para decidir se usa la cuota restante más baja entre las ventanas del cliente. Si quedan 75 % por sesión y 22 % por semana, se usa 22 %. Un rol preferido puede inclinar la decisión cuando hay hasta diez puntos de diferencia.
- Los borradores, revisiones y tareas pequeñas requieren al menos 15 % disponible. Para las demás se exige 30 % en P0/P1 y 60 % en P2/P3. Son mínimos de admisión, no una predicción de lo que gastará la tarea. Se vuelve a consultar antes del envío.
- El límite es una llamada simultánea por cliente entre ejecuciones de `auto` que comparten el mismo directorio de estado. Las sesiones iniciadas por fuera pueden consumir cuota en paralelo. Se reducen las plazas si faltan CPU, RAM o disco. `--power eco` limita a una y `--power balanced` a dos.
- Otra IA revisa la propuesta. Los cambios se prueban uno a uno sobre la última versión integrada. Se permite una corrección con nueva revisión si hay un rechazo explícito o fallan las pruebas. Estas llamadas también consumen cuota.
- Si un cliente falla y se confirma cuota agotada sin cambios, la tarea vuelve al reparto. Si quedaron ediciones o el resultado es incierto, se conserva la copia y se requiere revisión. [Cómo se aíslan, comprueban e integran los cambios](docs/aislamiento.md).

### Si prefieres escribir los comandos

Desde una carpeta de confianza con el plan ya aplicado y las decisiones tomadas, ejecuta solo el paso que necesites. El asistente `harness auto` ofrece la misma ruta con explicaciones.

```sh
harness auto setup
harness auto quota
harness auto checkpoint
harness auto plan --draft
harness auto draft
harness auto approve
harness auto checkpoint
harness auto plan
harness auto run --workers 4
```

Si ya están los borradores, omite los dos comandos con `draft`. Para solicitar una vista previa legible por programas, añade `--json` a `quota`, `plan` o `status`. Los comandos de planificación y ejecución usan los scripts de tu proyecto. Los clientes y los scripts heredan los permisos de tu usuario. Las copias Git separan ediciones, pero no constituyen una barrera de seguridad. Usa solo proyectos de confianza y evita secretos o código que no puedas compartir.

| Mientras trabaja | Resultado |
| --- | --- |
| `harness auto watch` | En otra terminal abierta en la misma carpeta, muestra tareas, cuotas observadas, recursos y avisos. Pulsa **p** para pausar, **s** para detener o **q** para cerrar el monitor externo. |
| `harness auto priority inventario 0` | Da prioridad a la tarea en el próximo reparto. Sustituye `inventario` por un nombre del tablero. |
| `harness auto pause` | Deja terminar las llamadas en curso y pausa antes de seguir. |
| `harness auto stop` | Solicita detener los clientes activos. No deshace commits ni cancela lo ya consumido. |
| `harness auto status` | Consulta el progreso guardado sin abrir las IA. |
| `harness auto resume --wait 3600` | Retoma la sesión y permite esperar hasta una hora acumulada por cuota o recursos. No compra créditos. |
| `harness auto recover inventario` | Muestra la copia conservada. Tras revisar cambios, procesos y cuota, añade `--reviewed` para liberar la reserva sin borrar la carpeta. |

La ejecución admite `--rounds` (100 por defecto), `--timeout` (1 800 segundos por llamada), `--idle` (900 segundos sin salida) y `--wait` (0 por defecto). Si el cliente solo emite la respuesta final, ajusta `--idle` a la duración esperada. Una pausa controlada devuelve el código 3. Si vence la autorización, repite `harness auto setup`. Evita ejecutar a la vez `auto`, `team run` y `night --dispatch` sobre la misma carpeta.

Al terminar, revisa los cambios con `git log -5 --oneline` y `git show --stat`. La rama de trabajo se queda en tu computadora. Tú decides cuándo publicar.

## Preparar tu equipo

Elige **Preparar herramientas** desde el asistente. También puedes revisar lo que falta sin instalar nada desde la carpeta de tu proyecto.

```powershell
harness compilers
harness compilers --install
```

La segunda orden pide permiso. Detecta Rust, C y C++, CMake, JavaScript y TypeScript, Python, Go, Java, .NET y Roblox. En Windows x64 usa WinGet para los paquetes del sistema y el instalador del juego para las herramientas de Roblox. Puede pedir permisos, aceptar licencias o reiniciar la terminal. Descarga solo lo que reconozca como pendiente. Consulta [qué detecta, qué instala y cómo comprobarlo](docs/compiladores.md).

### Qué instala cada opción

| Acción | Para qué sirve | Qué cambia |
| --- | --- | --- |
| `harness deps` | Ver qué te falta para usar los dos harness | Solo revisa Git, Bash y Python. Con `--json` indica las rutas |
| `harness deps --install` | Preparar Windows 10 u 11 x64 | Descarga solo los componentes que faltan. Enseña su tamaño y pide permiso |
| `harness deps --install --portable` | Usar versiones privadas aunque ya existan en el equipo | Reutiliza las copias privadas si están listas |
| `harness deps --install --tools` | Compilar y validar un juego desde su carpeta principal | Prepara la base y ejecuta el `setup` de Roblox. Verifica Rojo, Lune, StyLua, Selene, Luau LSP y los tipos de Roblox dentro de `.rbx` |
| `harness deps --install --studio` | Abrir y jugar el resultado en Windows | Solicita a WinGet el paquete `Roblox.RobloxStudio`. El instalador y el inicio de sesión pueden requerir interacción |
| `harness doctor` | Revisar lo que necesita un proyecto concreto | Ejecuta el diagnóstico de la plantilla. También puede señalar integraciones opcionales |

El instalador de PowerShell verifica SHA-256 antes de reemplazar la CLI y agrega `%LOCALAPPDATA%\HarnessSDD\bin` al PATH del usuario. Si `harness` no aparece, vuelve a abrir PowerShell y revisa `Get-Command harness -All`. El ejecutable descargado directamente también funciona sin configurar el PATH.

La CLI descarga [Git para Windows 2.56.1.2](https://github.com/git-for-windows/git/releases/tag/v2.56.1.windows.2) con Git Bash y [Python 3.13.18](https://github.com/astral-sh/python-build-standalone/releases/tag/20261215) cuando hacen falta. Comprueba tamaño y SHA-256 **antes de extraerlos**. Guarda las copias en `%LOCALAPPDATA%\HarnessSDD\runtime`, sin permisos de administrador. Solo las añade al PATH de la CLI y sus procesos. Para usar ese intérprete ejecuta `harness python -V`. Puedes indicar otro directorio absoluto de confianza con `HARNESS_RUNTIME_DIR`.

### Supervisión en Windows nativo

La CLI ejecuta [SDD](https://github.com/AlexisSM377/harness-ssd-template) con Git Bash y Python de Windows y [Roblox](https://github.com/FranciscoCV2707/roblox-sdd-harness) con Python de Windows. Usa las órdenes de Harness para activar el adaptador. Los scripts originales pueden depender de funciones de Linux cuando se invocan directamente.

| Quiero… | Orden dentro del proyecto |
| --- | --- |
| Probar el proyecto durante un máximo de 15 minutos | `harness supervise check --timeout 900` |
| Limitar el grupo a 4 GiB de memoria y 20 minutos de CPU acumulada | `harness supervise verify --memory-mib 4096 --cpu-seconds 1200` |
| Repetir las pruebas al detectar cambios, hasta 60 lecturas | `harness supervise watch --cycles 60 --interval 60` |
| Crear `build/game.rbxlx` sin publicar el juego | `harness supervise build` |
| Instalar las herramientas de Roblox y solicitar Studio | `harness deps --install --tools --studio` |
| Consultar la CI de SDD con GitHub CLI autenticada | `harness monitor --fetch` |
| Revisar salidas antiguas de SDD sin borrarlas | `harness artifacts` |

La supervisión local limita el árbol de procesos y revisa el disco. No envía tareas a IA. En SDD revisa `init.config.sh` y usa `harness setup` para configurar las pruebas de tu aplicación. Si no hay pruebas configuradas, validar la plantilla no demuestra que tu aplicación funcione. Los comandos del proyecto deben funcionar en Windows. Para comprobar una partida abre el archivo en Studio y pulsa **Jugar**.

Lee la [guía de supervisión](docs/windows-supervision.md) para sesiones largas, límites de recursos, cuotas locales, informes de pruebas, monitor y limpieza. Si falla una descarga, verifica el acceso a `github.com` y `release-assets.githubusercontent.com` y repite la orden. Si falta WinGet, puedes [obtener Studio en Roblox](https://create.roblox.com/).

## Cómo usar el panel

Pulsa **Tab** para elegir una categoría, **↑ ↓** para moverte e **Intro** para entrar. Cada ficha muestra qué hace, cómo usarla, qué puede cambiar, si necesita internet y qué hacer después. **Esc** retrocede. Para una orden pendiente, **s** confirma. Puedes seleccionar una fila con el ratón y volver a pulsarla para abrirla.

![El asistente en la categoría Primeros pasos del panel de Roblox](docs/panel.svg)

| Categoría | Cuándo entrar |
| --- | --- |
| Primeros pasos | Instalar requisitos, abrir proyectos o revisar el diagnóstico |
| Proyecto y tareas | Elegir una tarea, consultar el plan o resolver bloqueos |
| Agentes | Pulsa A para repartir el trabajo, ver las cuotas y supervisar el lote |
| Pruebas | Ejecutar una revisión rápida, una auditoría o una verificación completa |
| Git y entrega | Revisar cambios, preparar una entrega o compilar el juego |
| Consumo y cuotas | Consultar CPU, memoria, tokens, reservas y metas |
| Perfiles | Ajustar el rigor de las pruebas o el rendimiento de Roblox |
| Guías y conexiones | Buscar instrucciones locales y revisar conexiones opcionales |
| Panel y terminales | Cambiar el aspecto, consultar avisos o abrir una terminal |

Pulsa **?** o **F1** para ver la guía interactiva. Si sabes lo que quieres hacer, usa **Ctrl+K** y escribe, por ejemplo, `compilar juego` o `cuotas`. La búsqueda acepta palabras sin acentos. También puedes consultar las fichas sin ejecutar ninguna acción desde PowerShell, incluso antes de crear un proyecto.

```sh
harness guia
harness guia pruebas
harness guia verificacion completa
harness --kind roblox guia compilar juego
```

Dentro de una carpeta se elige su guía automáticamente. Fuera de un proyecto se muestra SDD por defecto. Usa `--kind roblox` para ver las opciones del juego.


## Instalar en Linux, WSL2 y macOS

```sh
curl -fsSL https://raw.githubusercontent.com/FranciscoCV2707/harness-sdd-cli/v4.0.0/install.sh -o install-harness.sh
sh install-harness.sh
export PATH="$HOME/.local/bin:$PATH"
harness --version
harness
```

Si tu terminal no incluye `~/.local/bin`, guarda la línea `export` en `~/.bashrc` o `~/.zshrc`. El instalador selecciona Linux x86-64, macOS Intel o macOS Apple Silicon y comprueba el archivo con SHA-256. En macOS el binario se distribuye sin notarización de Apple. También puedes descargar los [ejecutables y sus sumas de verificación](https://github.com/FranciscoCV2707/harness-sdd-cli/releases/tag/v4.0.0).

- Para actualizar el binario de usuario ejecuta `harness upgrade --apply`. Sin `--apply` solo muestra información. No hay actualizaciones automáticas.
- Para fijar la versión, define `HARNESS_VERSION=v4.0.0` antes de ejecutar el instalador. `HARNESS_BIN_DIR` acepta una ruta absoluta alternativa. Para instalar sin conexión, coloca el binario y su `.sha256` en un directorio de confianza e indica la ruta en `HARNESS_OFFLINE_DIR`.
- Para compilar desde el código fuente usa Rust estable reciente, 1.101 o posterior en Windows. Ejecuta `cargo install --git https://github.com/FranciscoCV2707/harness-sdd-cli.git --tag v4.0.0 --locked -j 2`.
- En Linux y macOS prepara Git, Bash y Python 3.10 o posterior con tu gestor de paquetes. `harness deps` comprueba su disponibilidad y `harness deps --install --tools` prepara los binarios de Roblox en las plataformas admitidas por tu versión del juego.

## Crear o abrir un proyecto

Desde una carpeta vacía, escribe `harness`. Elige con el ratón o las flechas y pulsa Intro. Dentro de un proyecto se abre su tablero. `harness home` vuelve al selector desde cualquier carpeta. Si la salida está redirigida, `harness` dentro de un proyecto imprime un resumen de las tareas y termina.

```sh
harness new Faro --stack roblox
harness new MiApp --stack rust
harness open ./Faro
harness open --all
```

`new` muestra el destino y pide autorización antes de descargar y ejecutar una plantilla fijada a un commit. Requiere Git para descargarla. Para usar tu propio clon, añade `--source RUTA`. `--yes` acepta la operación y evita abrir la TUI. Elige una carpeta **nueva** con un directorio padre existente. Si ya tienes una aplicación sin harness, guarda tus cambios y usa `harness new MiApp --import` para aplicar SDD en esa carpeta. `open` solo abre proyectos que ya tienen un harness.

| Opción de `--stack` | Resultado |
| --- | --- |
| `roblox` | Juego con borrador. Admite `--plan archivo.json` para importar un plan |
| `web` | Lista de tareas con HTML, CSS, JavaScript y almacenamiento local |
| `mobile` | Aplicación web progresiva con manifiesto y caché para uso sin conexión |
| `desktop` | Aplicación de escritorio con Python y Tkinter |
| `rust` | Contador de texto con Cargo sin dependencias de terceros |
| `custom` | Plantilla SDD general sin aplicación de ejemplo |

Las cuatro aplicaciones de ejemplo incluyen `app/` y `ARRANQUE.md` con sus pruebas. Ejecútalas según la guía y configura los informes en `init.config.sh` si quieres que el harness las incluya en su verificación. Roblox tiene su propio generador y su propio plan.

## Trabajar en varios proyectos

```sh
harness -C ./Faro tui --also ./MiApp
harness -C ./Faro tui --also ./MiApp --live --interval 60
harness -C ./Faro diff
harness -C ./Faro inbox
harness -C ./Faro route --native
```

El panel abre en modo local. Revisa los metadatos de cada tablero cada tres segundos y redibuja al recibir cambios o interacción. `--also` acepta varias rutas relativas a la carpeta donde ejecutaste la CLI. `--live` autoriza leer los paneles de **todos los proyectos indicados** mediante sus scripts. Con `l` y después `s` autorizas la consulta del proyecto seleccionado. Se permiten dos consultas simultáneas de panel, con tope de 15 segundos (60 para SDD en Windows) y 4 MiB por lectura. El intervalo se puede ajustar de 5 a 3600 segundos.

| Tecla o gesto | Acción |
| --- | --- |
| `P` (Mayús + p) | Planear con una IA, aplicar un plan, continuar una tarea o revisar el resultado |
| `Ctrl+K`, `Tab`, `?` | Buscar una acción, recorrer el menú o consultar la ayuda |
| `↑` `↓`, `j` `k`, Intro, Esc | Seleccionar, abrir o volver. `s` confirma una orden pendiente |
| `n` o clic | Cambiar de proyecto |
| `o`, `z`, `m` | Alternar prioridad o nombre, ocultar la barra lateral, cambiar tema |
| `[` `]` o arrastrar el separador | Cambiar el ancho de los paneles |
| `i`, Intro, `x` | Ver incidencias de todos los proyectos, ir a la tarea o descartar el aviso hasta que se resuelva |
| `l`, `r` | Activar lecturas en vivo de un proyecto de confianza o actualizar |
| `f`, `v` | Con `l` activo, auditar o revisar diferencias Git preparadas y sin preparar |
| `h`, `a`, `p` | Con `l` activo, revisar agentes, cuotas y reparto |
| `u` o `d`, `G`, `y` | Consumo y ritmo, configurar metas e historial nocturno |
| `e`, `R`, `b` | Preferencias de rol, preparar un relevo, consultar el encargo seleccionado |
| `t`, `+`, Intro, `x` | Ver terminales, crear, conectar o cerrar la seleccionada con confirmación |
| Re Pág, Av Pág, rueda | Desplazar el detalle |
| `q` o `Ctrl+C` | Salir del panel |

La bandeja agrupa avisos repetidos, prioriza bloqueos y distingue tareas en curso de cierres recientes. Una tarea en curso sin cambios en el tablero durante 15 minutos observados genera una señal de revisión. Las pausas largas de la aplicación se descuentan. El silencio no cancela ni reenvía trabajos.

Se conservan hasta 24 proyectos recientes. Usa `harness config` para ver las rutas, los roles y las metas. La configuración visual corresponde al primer proyecto del panel y se guarda al cambiarla en `tui.json` dentro de su directorio de estado. Puedes editar el objeto `keys`, por ejemplo `{"N":"n","T":"t"}`, para añadir atajos de navegación en mayúsculas. `G`, `R` y `P` están reservadas. La confianza de `--live` nunca se guarda.

## Terminales que sobreviven al cierre del panel

```sh
harness terminal start pruebas
harness terminal list
harness terminal attach pruebas
```

La consola abre en la raíz del proyecto. Usa `Ctrl+]` o `Ctrl+5` para separarte. Vuelve a conectarte con `attach` o entra con `t` desde la TUI. Para terminar la consola escribe `exit` dentro de ella o ejecuta `harness terminal stop pruebas`. Cerrar la sesión puede interrumpir el trabajo en primer plano.

El supervisor usa una pseudoterminal local y una conexión autenticada a `127.0.0.1`. Admite un cliente interactivo por consola. El contenido de la pantalla permanece en memoria, con historial limitado. Usa `cmd.exe` en Windows y `/bin/sh` en Unix. Los procesos conservan tus permisos. El trabajo se mantiene mientras sobreviva el supervisor en la misma máquina, incluso al cerrar la TUI. Reiniciar el equipo termina las sesiones.

## Auditoría, metas y reparto

```sh
harness audit
harness goal --done 8 --tokens 50000
harness stats
harness roles set implement codex
harness roles set review claude
harness roles list
harness route
harness handoff motor --role review --from codex
```

- `audit` guarda la referencia inicial y en lecturas posteriores muestra archivos nuevos, modificados y eliminados, incluidos cambios sin commit. Comprueba identificadores, dependencias, ciclos y estados incoherentes. Excluye actividad interna del equipo, archivos ignorados sin seguimiento y cachés habituales. `diff` muestra diferencias Git acotadas y nombres de archivos nuevos.
- `stats` compara cierres y reaperturas observados en dos ventanas de siete días. Indica si la observación fue parcial. Reutiliza registros verificados y vuelve a calcular cambios o rotaciones de recibos. Separa consumo confirmado, reservas y registros de Crew. Solo informa tokens por tarea si hay evidencia suficiente. `goal` define avisos, no garantiza un límite facturable. `goal --clear` elimina las metas.
- `roles` admite `spec`, `implement`, `review`, `design` y `test`. Usa `roles clear implement` para volver a la selección automática. `route` considera prioridades, dependencias, conflictos de archivos, cuotas, preferencias y recursos. `route --native` filtra tareas y clientes admitidos por la ejecución directa.
- `handoff` prepara una recomendación local y la orden para consultar el contexto. Cambia `motor` por una tarea real. Para proponer un sustituto exige al menos 10 % de cuota observada y que esté libre. Si la tarea sigue reservada, concíliala primero. No detiene al cliente, transfiere conversaciones ni envía instrucciones automáticamente.

## Supervisión nocturna y gasto

Para una jornada aproximada de 24 horas, abre una terminal persistente y ejecuta dentro de ella el último comando.

```sh
harness terminal start noche
harness terminal attach noche
harness night --cycles 1440 --interval 60 --audit --check --retries 1
```

`night` emite una línea JSON por ciclo. Al detectar cambios en el código, el tablero o el commit, repite los controles. Si el árbol cambia durante una prueba, invalida el resultado y pausa el reparto. `--retries` permite de cero a tres reintentos de pruebas locales sin cambios de código. El valor predeterminado es cero. Nunca reenvía automáticamente una consulta fallida a un modelo.

Antes de probar o repartir comprueba la capacidad del proyecto, la carga de CPU y un mínimo de 2 GiB libres tanto en RAM como en disco. Si falta una lectura, puede pausar la ejecución adaptativa con código 3. Limita la concurrencia de Cargo, Rust Test, CMake y Go a entre uno y cuatro trabajos, conservando topes menores del usuario.

**El flujo anterior funciona sin llamadas a modelos.** Usa solo proyectos de confianza. Sus propios scripts se ejecutan con tus permisos. Para una propuesta de IA opcional, revisa primero `team quota`, `team plan` y `route --native`. Comprueba que tus cuentas tienen cuota incluida y desactiva las recargas. `team declare codex 30` solo registra una declaración local durante 30 minutos. La CLI no controla la facturación de los proveedores.

- `team run --included` solicita como máximo una propuesta después de la auditoría. `night --audit --check --dispatch --included --max-starts 1` permite lo mismo bajo supervisión. Sin esta autorización no se inicia un cliente en el modo nocturno.
- SDD usa `team query` con Codex o Claude y contexto acotado. Lee la respuesta con `harness proposal TAREA`. La CLI nunca ejecuta la respuesta ni aplica parches automáticamente.
- Roblox usa `crew start --direct --workers 1` y un presupuesto de 16 000 tokens. Requiere plan aplicado y aprobado, cuotas manuales vigentes de Claude y Codex y una vista previa coincidente. `harness no-extras --cents 0` pone en cero el presupuesto externo y el mensual de Roblox. Si ya registraste suscripciones, usa su importe mensual en centavos de USD. El tope de extras seguirá en cero.
- `history` conserva 1440 muestras y las reservas de envío. Una reserva incierta bloquea nuevos envíos. Revisa `team status` antes de conciliar. Usa `recover TAREA` en SDD o `recover TICKET --stopped` en Roblox solo tras verificar que se detuvo. Retira después la reserva local con `history --clear TAREA --reviewed`.
- Las rutas recientes, la configuración, las propuestas y el historial se almacenan fuera del repositorio en `~/.harness-sdd-cli` o en el directorio absoluto `HARNESS_STATE_DIR`. Mantén ese directorio privado. Las propuestas pueden contener código del proyecto.

### Cambios para usuarios de la versión 2

Los proyectos existentes se abren con `harness open RUTA`. `night --audit`, `team run --included` y las vistas de uso y auditoría ahora emplean el flujo descrito arriba. Para el coordinador de equipo anterior usa `team run --included --legacy`. Ese flujo, `resume` y la supervisión explícita de sesiones de Herdr conservan sus requisitos originales. Las órdenes `factory` y `herdr` siguen disponibles como [compatibilidad opcional](docs/legacy.md). No se instalan ni se arrancan al abrir el panel.

### Instalación avanzada con un clon local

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

## Referencia rápida

Usa `-C RUTA` para elegir proyecto. Las rutas relativas de instalación y actualización parten de esa carpeta. `projects` enumera los proyectos instalados en las carpetas hijas. `detect` busca la raíz sin cruzar un límite de Git. En proyectos con ambos lanzadores prioriza Roblox. `--kind sdd` y `--kind roblox` eligen un adaptador de forma explícita.

| Orden después de `harness` | SDD | Roblox |
| --- | --- | --- |
| `start`, `ai` | Asistente y elección de cuenta | Asistente y elección de cuenta |
| `compilers --install` | Herramientas del lenguaje | Base y herramientas del juego |
| `roadmap`, `roadmap --apply` | Propuesta y alta de tareas pendientes | Propuesta y borradores de diseño y tareas |
| `review`, `review --check TAREA` | Revisión humana o nueva comprobación de una tarea habilitada | Revisión de la tarea y el diseño aprobado |
| `supervise check`, `supervise watch` | Verificar una vez o por cambios | Verificar una vez o por cambios |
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

## Mantenimiento y verificación

Para comparar una plantilla local usa `harness update --source RUTA`. SDD admite `--apply` con historial completo y un árbol de trabajo limpio. En Roblox crea una copia nueva y revisa las diferencias antes de migrar. `upgrade` actualiza el ejecutable de usuario y `update` opera sobre el proyecto.

Desde el repositorio de la CLI, con Rust, Git, Python 3 y ambos clones locales, puedes repetir las comprobaciones.

```sh
cargo fmt --all -- --check
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --bin harness
python3 tests/home_pty.py target/debug/harness
python3 tests/tui_pty.py target/debug/harness
python3 tests/start_pty.py target/debug/harness
python3 tests/supervision.py target/debug/harness
python3 tests/batch_pty.py target/debug/harness ../harness-ssd-template ../roblox-sdd-harness
python3 tests/drafts_pty.py target/debug/harness ../harness-ssd-template ../roblox-sdd-harness
python3 tests/parallel_pty.py target/debug/harness ../harness-ssd-template
python3 tests/contracts.py target/debug/harness ../harness-ssd-template ../roblox-sdd-harness
python3 tests/package.py debug test-dist
```

Las pruebas de pseudoterminal en Python se ejecutan en Linux o WSL. La prueba de cuatro clientes usa una barrera para comprobar que las llamadas coinciden en el tiempo. Comprueba pausa y reanudación, cuatro revisiones con un cliente distinto del autor en cada tarea, cinco ejecuciones de la suite y un tablero completo. La prueba nativa de los cuatro supervisores corre en los tres sistemas. Para repetir además el recorrido completo de Roblox en Linux, con una caché local de herramientas ya instalada, usa `python3 tests/game_parallel_pty.py target/debug/harness ../roblox-sdd-harness /ruta/al/juego/.rbx`. Ejecuta la verificación del candidato y la del proyecto integrado.

Las pruebas de contrato crean proyectos temporales y consultan los adaptadores reales. En Windows descargan las herramientas verificadas en una carpeta temporal, quitan Git y Python del PATH de prueba, instalan dos veces y comprueban una orden de prueba real de SDD y las herramientas de Roblox. También comprueban la supervisión de procesos, las decisiones de aprobación y el monitor con una cola de CI simulada. Las solicitudes a agentes y las instalaciones por WinGet se simulan sin credenciales ni compras. Estas pruebas no cubren una sesión real con cada proveedor, una instalación real de Visual Studio ni una partida dentro de Studio. La prueba del instalador cubre rutas con espacios, reinstalación y rechazo de descargas alteradas.

La validación de esta versión usa [SDD fd8b8ac](https://github.com/AlexisSM377/harness-ssd-template/commit/fd8b8ac04d90b9ff19d1b8a7df01c5d9798c19b7) y [Roblox 25.0.0 (89b6805)](https://github.com/FranciscoCV2707/roblox-sdd-harness/commit/89b680532f29594e38028488916d23a9746bc4af). La CI se ejecuta en repositorios públicos. Prueba Linux, Windows y macOS Apple Silicon. Para macOS Intel compila de forma cruzada y comprueba la arquitectura y la firma local. Consulta el [historial por versión](CHANGELOG.md).
