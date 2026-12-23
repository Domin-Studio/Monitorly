# Themes

A theme is a set of colours for light and dark mode, with corners and fonts. The same theme can be used for the dashboard and
for status pages, so both can carry the colours of your company.

## Create one

Open **Settings**, **Themes** and choose **New theme**. Start from the standard colours or from one of the included palettes,
then change what you like. The preview shows the result at once. Every theme has a light and a dark palette.

Editors, administrators and owners can create, change and delete themes. An organisation can have up to 100.

**Contrast.** If text and background are too similar, a warning appears. You can save the theme anyway: a stronger shade is
then shown in place of the colour that would be hard to read.

## Use it in the dashboard

- **For yourself:** choose it under **Settings**, **Profile**, **Colours**. This applies to the browser you are using. The included
  palettes are in the same list.
- **For everyone:** in the menu of the theme, choose **Use as default for everyone**. Only administrators and owners can do this. People
  who have chosen colours of their own keep them. The default theme cannot be deleted until another one is chosen.

Light, dark or system is a separate choice in the same place. The dashboard uses the colours, fonts and corners of a theme. Page width,
text size, card style and background picture apply to status pages only.

## Use it on a status page

In the [editor](status-pages.md), open the theme panel. Your themes are listed under **Your themes**. A click applies one, and
you can still change details for this page. **Save as theme** keeps the current look for other pages.

A status page gets a copy. If you change the theme later, published pages stay as they are until you apply it again and publish.

## Export and import

**Export** in the menu of a theme saves it as a JSON file. **Import** reads such a file, for example in another organisation or on
another server. Pictures are not part of the file: a theme with a background picture needs the picture uploaded there again.

A file can also be written by hand. Missing entries get their default:

```json
{
  "name": "Night shift",
  "theme": {
    "radius": 4,
    "colors_dark": { "background": "#0b0f14", "accent": "#ffb000" }
  }
}
```

The colours are `background`, `surface` (cards), `text`, `muted`, `border`, `accent`, `up`, `degraded`, `down` and `maintenance`,
written as `#rrggbb` or `#rrggbbaa`. Through the [API](api.md), themes are under `/api/v1/orgs/{org}/themes`; the
[description](openapi.yaml) lists every field.
