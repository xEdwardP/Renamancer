# Renamancer

Renamancer es una aplicación de escritorio en español para renombrar archivos por lotes. Permite comparar los nombres originales y propuestos, corregir un nombre a mano y elegir qué archivos incluir antes de aplicar los cambios.

## Instalación

1. En Windows 10 o Windows 11 de 64 bits (x64), abre `Renamancer_1.0.0_x64-setup.exe`.
2. Sigue los pasos del instalador en español. Renamancer se instala para tu cuenta de Windows. Si falta Microsoft Edge WebView2 Runtime, el instalador requiere conexión para descargarlo.
3. Abre **Renamancer** desde el menú Inicio. Una vez instalado WebView2, puedes usar la aplicación sin conexión.

El instalador se distribuye sin firma digital. Windows puede mostrar un aviso de editor desconocido. Verifica que obtuviste el archivo de una fuente de confianza.

## Renombrar un lote

1. Pulsa **Seleccionar archivos** y elige archivos de una misma carpeta local. La aplicación compara los nombres y verifica los destinos en carpetas compatibles con las operaciones de renombrado.
2. Elige una regla. **Episodio** extrae el número del nombre. **Regex** usa un patrón y un reemplazo. **Numerar** asigna números en el orden visible. **Texto** permite reemplazos, prefijos, sufijos y cambios de mayúsculas.
3. Revisa **Nombre propuesto** y **Estado**. Puedes desmarcar archivos o usar **Editar nombre** junto a una propuesta. La edición manual cambia el nombre base, mientras que la extensión se controla desde la regla.
4. Pulsa **Aceptar y renombrar** para aplicar las filas **Listo** o **Rechazar** para descartar la vista previa. Si el lote cambia tras la última revisión, Renamancer muestra la propuesta actualizada y pide confirmar de nuevo.

Por ejemplo, con la regla **Episodio** y la temporada 1, `video.1.mp4` y `video.12.mp4` se proponen como `S01E01.mp4` y `S01E12.mp4`. El informe distingue los cambios aplicados, las omisiones y los archivos que necesitan atención.

## Recuperación y desinstalación

Si un cierre interrumpe un lote, vuelve a abrir Renamancer con la misma cuenta de Windows. Usa **Revertir**, **Dejar el lote como está** o **Volver a comprobar** cuando la aplicación ofrezca esas acciones. Si el resultado sigue siendo incierto, revisa los nombres en la carpeta antes de iniciar otro lote.

Para desinstalar, resuelve primero cualquier recuperación pendiente y busca **Renamancer** en la lista de aplicaciones de Windows.

## Compilar el instalador

En Windows x64, instala Rust con el destino MSVC x64, las herramientas de compilación de C++ de Visual Studio, Node.js con npm y WebView2. Ejecuta estos comandos desde la raíz del repositorio.

```powershell
npm ci
npm run tauri -- build --target x86_64-pc-windows-msvc -- --locked
```

El instalador se genera en `target/x86_64-pc-windows-msvc/release/bundle/nsis/`. La primera compilación requiere conexión para descargar dependencias y herramientas de empaquetado que falten.
