# Preparar las herramientas de cada proyecto

Abre PowerShell en la carpeta de la aplicación o del juego. Si te encuentras en otro directorio, indica la ruta con `-C`.

```powershell
harness -C ".\Mi proyecto" compilers
harness -C ".\Mi proyecto" compilers --install
```

1. La primera orden muestra qué archivo motivó cada recomendación, qué herramientas encontró y qué falta. Puedes consultar una carpeta antes de instalar el harness.
2. La segunda orden muestra el plan, pide permiso y prepara solo las herramientas pendientes. Revisa las descargas y los diálogos de Windows. Si cancelas antes de confirmar, podrás repetir el comando cuando quieras.
3. Si instalaste algo con WinGet, cierra la terminal y abre una nueva para recoger los cambios del PATH. Vuelve a ejecutar `harness compilers`. El código 2 tras una instalación indica que todavía faltan herramientas visibles en esa sesión.
4. Sigue las instrucciones de `ARRANQUE.md` si partiste de una aplicación de ejemplo. En un proyecto de confianza, `harness doctor` consulta también los requisitos propios del harness. Configura las pruebas con `harness setup` en SDD. Para validar los cambios ejecuta `harness check`.

Puedes revisar los requisitos, preparar una aplicación y ejecutar sus pruebas sin iniciar sesión en una IA. El instalador no compra software, contrata servicios ni usa tokens. Revisa las licencias de los productos externos para el uso que tengas previsto. WinGet y los instaladores pueden solicitar permisos de administrador o la aceptación de condiciones.

## Qué busca

La revisión lee nombres de archivos y, si existe, el campo `sdk.version` de `global.json`. Busca desde la raíz del harness o la carpeta indicada hasta tres subdirectorios de profundidad. Incluye proyectos con varias aplicaciones, por ejemplo `app/Cargo.toml`, `packages/web/package.json` y `services/api/go.mod`. Descarta dependencias, carpetas ocultas, directorios internos, pruebas, ejemplos y enlaces. La revisión tiene límites de 512 carpetas y 16 384 entradas. Si se supera un límite, se avisa y no se inicia la instalación.

| Archivos o proyecto | Herramientas en Windows x64 | Origen |
| --- | --- | --- |
| Harness SDD o Roblox | Git, Bash y Python, incluidas copias privadas | `harness deps --install` |
| `Cargo.toml`, `.rs` | Rust y Cargo, con MSVC y SDK de Windows | `Rustlang.Rustup` y la carga de C++ |
| `CMakeLists.txt`, `.vcxproj`, C o C++ | MSVC x64, Windows SDK y CMake si corresponde | `Microsoft.VisualStudio.2022.BuildTools`, `Kitware.CMake` |
| `package.json`, `tsconfig.json`, JavaScript o TypeScript | Node.js LTS | `OpenJS.NodeJS.LTS` |
| `pyproject.toml`, `requirements.txt`, `.py` | Python. En proyectos con harness se reutiliza la base | `Python.Python.3.13` en proyectos independientes |
| `go.mod`, `go.work`, `.go` | Go | `GoLang.Go` |
| `pom.xml`, `build.gradle`, `build.gradle.kts`, `.java` | JDK con `javac` | `Microsoft.OpenJDK.21` si falta |
| `.csproj`, `.fsproj`, `.vbproj`, C# o F# | SDK de .NET 10 por defecto. Respeta la versión mayor 8, 9 o 10 de `global.json` | `Microsoft.DotNet.SDK.8`, `.9` o `.10` |
| Juego creado con Roblox SDD Harness | Rojo, Lune, StyLua, Selene, Luau LSP y tipos de Roblox | `harness deps --install --tools` |

En Windows, la plantilla de escritorio usa `harness python`. El ejemplo web y la aplicación móvil usan Node para sus pruebas. El editor de Roblox sigue siendo opcional y se solicita por separado con `harness deps --install --studio`.

## Qué queda bajo tu control

- `harness compilers --json` entrega el informe sin escribir en el proyecto, ejecutar scripts ni invocar gestores de paquetes. `installed` indica presencia de archivos. Para verificar la versión exacta, las bibliotecas, las dependencias y el resultado de la compilación, ejecuta las pruebas del proyecto.
- La detección no ejecuta `npm install`, `pip install`, Gradle, Maven ni comandos definidos por el proyecto. Si solicitas instalar las herramientas de Roblox, la CLI pide autorización para ejecutar `harness.py setup` y guardar las herramientas en `.rbx`. Confirma únicamente en carpetas de confianza.
- `--yes` requiere `--install`. Autoriza el plan completo, incluido el instalador de Roblox si hace falta. La CLI no pasa opciones de aceptación automática de licencias a WinGet. Los identificadores de paquetes son fijos. Los manifiestos del proyecto no pueden suministrar órdenes al instalador.
- MSVC y el SDK pueden ocupar varios GB. Si Build Tools ya existe con componentes incompletos o está en una ubicación personalizada, usa Visual Studio Installer, selecciona **Modificar** y activa **Desarrollo para el escritorio con C++** junto con un SDK de Windows. Para usar `cl.exe` directamente abre la consola de desarrollador de Visual Studio.
- La detección de otros sistemas sirve para preparar manualmente los compiladores con tu gestor de paquetes. El instalador de herramientas propio de Roblox también funciona en los sistemas que admita el juego.

## Referencias técnicas

- [Comando install de WinGet](https://learn.microsoft.com/es-es/windows/package-manager/winget/install)
- [Catálogo público de paquetes de Microsoft](https://github.com/microsoft/winget-pkgs/tree/master/manifests)
- [Instalación de Visual Studio y de cargas de trabajo con WinGet](https://learn.microsoft.com/visualstudio/install/use-command-line-parameters-to-install-visual-studio)
- [Componentes de Visual Studio Build Tools](https://learn.microsoft.com/en-us/visualstudio/install/workload-component-id-vs-build-tools?view=vs-2022)
- [Instalación de Rust](https://rust-lang.org/tools/install/)
