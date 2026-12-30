# Usar las cuotas de tus suscripciones

Desde la carpeta de un proyecto SDD o Roblox SDD, abre `harness ai`. Instala cada cliente desde su sitio oficial y entra con tu cuenta habitual en su propia terminal. Puedes empezar con dos cuentas y añadir las demás después.

**Antes de autorizar trabajo**, desactiva las recargas y el uso de saldo, créditos o facturación por encima de tu plan. Si una cuenta no permite hacerlo o tienes dudas sobre un modelo, déjala fuera. Los proveedores pueden cambiar sus límites o cobrar una petición que cruce el límite. El programa no puede garantizar una factura de cero ni cancelar un cargo. La autorización de un lote también cubre las llamadas de revisión y corrección.

## 1. Comprueba los clientes que quieras utilizar

| Cliente | Comprobación en la terminal | Qué debe cumplirse |
| --- | --- | --- |
| [Codex](https://learn.chatgpt.com/docs/app-server) | `codex login status` | Sesión de ChatGPT. Comprueba que tampoco queden [créditos utilizables](https://help.openai.com/en/articles/12642688-chatgpt-rate-card-for-plus-pro-and-business) para después del límite. |
| [Claude Code](https://code.claude.com/docs/en/setup) | `claude auth status --json` | Cuenta de Claude.ai, inicio directo y uso extra desactivado. Configura la línea de estado del paso 2. |
| [Antigravity CLI](https://antigravity.google/docs/cli/commands/usage/) | `agy login --status` y `agy usage --json` | Cuenta personal de Google con cuota de Gemini. Desactiva el uso de créditos de IA. El editor por sí solo no basta. |
| [OpenCode Go](https://opencode.ai/docs/console/go/) | `opencode auth list` | Go activo, *Use balance* y recargas desactivados. Elige en `/models` el identificador exacto de tu modelo incluido, con prefijo `opencode-go/`. Sigue el paso 3. |

En Antigravity, `agy models` muestra los modelos disponibles. El predeterminado es `gemini-4-hydrogen-medium`, del [ejemplo oficial sin interfaz](https://antigravity.google/docs/cli/headless/). Si no figura en tu plan, elige otro Gemini individual incluido. En Bash o Zsh usa `export HARNESS_AGY_MODEL='ID'` y en PowerShell `$env:HARNESS_AGY_MODEL='ID'`, sustituyendo ID por su nombre real. El programa nunca elige otro proveedor si falla.

## 2. Conecta el indicador de Claude Code

Si no elegiste Claude, salta este paso. Comprueba que `harness --version` funcione en la terminal desde la que abres Claude. En el archivo de usuario `~/.claude/settings.json` o `$HOME\.claude\settings.json` en Windows, añade la propiedad [statusLine](https://code.claude.com/docs/en/statusline) al objeto existente. Conserva las otras propiedades. Si ya tienes un indicador, integra el comando en tu script para que reciba una copia del mismo JSON.

```json
{
  "statusLine": {
    "type": "command",
    "command": "harness quota-capture claude"
  }
}
```

Abre Claude Code y prepara tu plan. Después de una respuesta con datos de uso, aparecerá el porcentaje restante. Si todavía dice «cuota desconocida», falta la medición del cliente. No hace falta enviar un mensaje de prueba de pago.

El indicador solo registra las ventanas de uso y una huella de la cuenta. La medición caduca a los cinco minutos o antes si se reinicia una ventana. Mientras se ejecutan tareas, los eventos de uso compatibles de Claude actualizan la medición. Si tu versión no los emite, necesitarás una lectura reciente del indicador para seguir asignando tareas a Claude. Evita cambiar de cuenta durante el lote.

## 3. Conecta la consulta de OpenCode Go

Si no elegiste Go, salta este paso. Para consultar el uso automáticamente, proporciona **la clave del mismo suscriptor y espacio de trabajo que usa OpenCode**. El cliente puede mostrar solo el proveedor, sin la identidad del titular. Harness no puede comprobar que ambas cuentas coincidan. Si cambias la cuenta, vuelve a conectar la consulta.

Abre una terminal privada. En Linux o macOS con Bash o Zsh, pega estas instrucciones y después introduce la clave cuando se solicite.

```sh
printf 'Clave de consulta de Go (oculta) '
read -r -s HARNESS_GO_USAGE_KEY
printf '\n'
export HARNESS_GO_USAGE_KEY
```

En Windows con PowerShell, usa este comando.

```powershell
$env:HARNESS_GO_USAGE_KEY = [System.Net.NetworkCredential]::new('', (Read-Host 'Clave de consulta de Go' -AsSecureString)).Password
```

Usa esa terminal para el paso 4 y el lote. Después elimina la variable con `unset HARNESS_GO_USAGE_KEY` o `Remove-Item Env:HARNESS_GO_USAGE_KEY` en PowerShell. Evita otros procesos en esa terminal mientras la clave esté disponible. No la pegues en prompts, argumentos, archivos del proyecto ni perfiles del shell.

Harness usa el `curl` del sistema para consultar por HTTPS [el uso de Go](https://opencode.ai/docs/console/go/) en `https://opencode.ai/inference/go/v1/usage`. Pasa la cabecera por una tubería privada y elimina la variable del entorno de los agentes. No lee el almacén de claves de OpenCode. Si la clave está presente y la consulta falla, se bloquea ese cliente.

Si prefieres mantener la clave fuera de Harness, puedes conectar la salida JSON actual del mismo endpoint a `harness quota-capture opencode` por entrada estándar. Esta alternativa requiere una lectura nueva cada cinco minutos como máximo. No reutilices una respuesta antigua. Las capturas locales dependen de que su origen sea confiable.

## 4. Autoriza las cuentas y comprueba la capacidad

```sh
harness auto setup
harness auto quota
harness auto plan
```

En `setup`, indica por ejemplo `codex,claude,agy,opencode` o solo `codex,agy`. El permiso es por proyecto y dura 24 horas. La consulta de cuotas lee la sesión y las ventanas de uso sin enviar trabajo a los modelos. La vista previa permite verificar el reparto antes de aprobar y ejecutar el lote. Sigue la [guía principal](../README.md) para la aprobación y ejecución.

**Cómo leer las cifras**. Si quedan un 80 % para cinco horas y un 22 % para la semana, cuenta el 22 %. Un porcentaje no equivale a un número exacto de tareas. La disponibilidad puede cambiar por otras sesiones. En `harness auto quota --json`, `remaining` es el porcentaje disponible redondeado hacia abajo, `reset` es el reinicio de la ventana limitante en segundos Unix cuando se conoce y `source` identifica la lectura. Si `remaining` es `null`, consulta `reason` y corrige ese cliente. No se le asigna trabajo mientras falten datos.

Solo usa proyectos, scripts, extensiones y configuraciones de clientes de confianza. El modo automático conserva los controles de permisos de los clientes, que pueden rechazar una acción sin interfaz. Las copias Git separan cambios, pero no aíslan el acceso al sistema. Las lecturas guardadas se encuentran en `~/.harness-sdd-cli/quota-*.json` o en el directorio privado indicado por `HARNESS_STATE_DIR`, fuera del proyecto.

## Qué se prueba sin gastar cuota

`cargo test --locked --bin harness providers::` comprueba datos simulados de los cuatro clientes, fechas y reinicios, errores por formato, expiración y cambios de cuenta. También comprueba que las salidas de herramientas de Claude y OpenCode no puedan hacerse pasar por la aprobación del revisor. Estas pruebas no usan suscripciones reales.
