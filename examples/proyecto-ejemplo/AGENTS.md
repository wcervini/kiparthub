# Proyecto de ejemplo de TecnoKey

Este texto pertenece al usuario y debe conservarse tras importar componentes.

## Notas propias

- Proyecto de demostración para abrir en KiCad 9/10.
- El componente importado es sintético y solo sirve como ejemplo.

<!-- TECNOKEY-PLUGIN:START -->
## Componentes y bibliotecas gestionadas por TecnoKey

> Sección gestionada automáticamente por el plugin TecnoKey.
> No editar manualmente entre los marcadores; el plugin la regenera.
> No contiene credenciales ni claves de API.

### Estructura del proyecto

- `libraries/symbols/TecnoKey.kicad_sym`: biblioteca de símbolos del proyecto.
- `libraries/footprints/TecnoKey.pretty/`: huellas KiCad del proyecto.
- `libraries/3dmodels/`: modelos STEP/VRML.
- `datasheets/<Fabricante>/<Referencia>/`: datasheets PDF oficiales.
- `.tecnokey/manifest.json`: inventario y trazabilidad de componentes importados.

### Convenciones de nombres

- Los símbolos y huellas gestionados usan como nombre base la referencia del fabricante (MPN) saneada.
- Las bibliotecas se registran con el apodo `tecnokey` en `sym-lib-table` y `fp-lib-table`.
- Todas las rutas de proyecto usan `${KIPRJMOD}` para que el proyecto sea trasladable.
- Los datasheets se guardan como PDF en `datasheets/<Fabricante>/<Referencia>/`.
- Los modelos 3D se guardan en `libraries/3dmodels/` y se enlazan desde la huella con `${KIPRJMOD}`.

### Fuentes y licencias

- Datos comerciales y de ciclo de vida: API de búsqueda de Mouser (cuando hay clave configurada).
- Símbolos, huellas y modelos 3D: archivos KiCad proporcionados por Component Search Engine / SamacSys u otra fuente autorizada indicada en el manifiesto.
- Solo se importan recursos cuando su licencia lo permite; la nota de licencia de cada componente queda en el manifiesto.
- Las credenciales se guardan fuera del proyecto (variables de entorno o configuración de usuario).

### Instrucciones para agentes

- Antes de modificar archivos de KiCad, revisa `.tecnokey/manifest.json` y esta sección.
- Para añadir o actualizar componentes usa las herramientas de TecnoKey (`tecnokey import`, `tecnokey import-file` o la interfaz del plugin) en lugar de editar a mano las bibliotecas.
- No elimines entradas ajenas de `sym-lib-table`, `fp-lib-table` ni el contenido de `AGENTS.md` fuera de los marcadores de TecnoKey.
- No escribas claves de API, tokens ni credenciales en archivos del proyecto.
- Conserva las rutas relativas `${KIPRJMOD}`; no las sustituyas por rutas absolutas.
- Valida cualquier cambio con `kicad-cli` (por ejemplo `kicad-cli sym export svg` y `kicad-cli fp export svg`) antes de dar por buena una biblioteca.

### Restricciones al modificar archivos KiCad

- No edites `sym-lib-table` ni `fp-lib-table` con reescrituras completas: preserva las entradas existentes.
- No cambies la escala, rotación o desplazamiento de un modelo 3D sin comprobarlo en el visor 3D de KiCad.
- No sustituyas un datasheet válido por otro duplicado; reutiliza el existente.
- Si falta un modelo 3D, la huella puede importarse con advertencia; no inventes modelos aproximados como si fueran oficiales.

### Catálogo de componentes importados

| Referencia | Fabricante | Estado | Proveedor | Datasheet | Símbolo | Huella | Modelo 3D | Importado |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| DEMO-REG-3V3 | TecnoKey Demo | Estado desconocido | Component Search Engine (manual) | ${KIPRJMOD}/datasheets/TecnoKey_Demo/DEMO-REG-3V3/DEMO-REG-3V3-demo.pdf | sí | sí | sí | 2026-12-18T09:02:55+00:00 |

#### Detalle de fuentes, datasheets y modelos 3D

- **DEMO-REG-3V3** (TecnoKey Demo):
  - Descripción: Regulador de ejemplo 3.3 V (sintético, no es un componente real)
  - Datasheet local: `${KIPRJMOD}/datasheets/TecnoKey_Demo/DEMO-REG-3V3/DEMO-REG-3V3-demo.pdf`
  - Símbolo: `libraries/symbols/TecnoKey.kicad_sym`
  - Huella: `libraries/footprints/TecnoKey.pretty/DEMO-REG-3V3.kicad_mod`
  - Modelo 3D: `libraries/3dmodels/DEMO-REG-3V3.step`
    - OK: el modelo usa una ruta relativa con ${KIPRJMOD}.
    - OK: escala del modelo 1:1.
    - OK: orientación del modelo en múltiplos de 90° (0, 0, 0).
    - OK: desplazamiento del modelo (0, 0, 0) mm compatible con los pads.
    - OK: dimensiones STEP aproximadas (7.00 x 6.50 x 1.70 mm) coherentes con los pads (8.30 x 6.10 mm).
  - Licencia: LICENSE.txt: Footprint y modelo STEP de demostracion derivados de las bibliotecas oficiales de KiCad (KiCad Libraries, CC-BY-SA 4.0, https://www.kicad.org/libraries/license/). El simbolo y el PDF de demostracion son sinteticos y no representan un componente real.
  - Advertencia: Estado comercial desconocido; no se pudo verificar.
<!-- TECNOKEY-PLUGIN:END -->
