// Package page renders a view's model as one static HTML page: the model
// embedded as JSON, and the script and style sheet that render it, inline.
// The page loads nothing, so it works opened from disk and kept as a CI
// artifact. It reads nothing but the model, which is its whole interface:
// another page or tool can render the same model.
package page

import (
	_ "embed"
	"encoding/json"
	"html"
	"io"
	"strings"

	"github.com/sdboyer/hypercase/internal/view"
)

//go:embed page.css
var style string

//go:embed page.js
var script string

// ModelID is the id of the script element that holds the page's model, as
// JSON.
const ModelID = "model"

// Write writes the page of a model. The model is JSON with every <, > and
// & escaped, so no text in it can end the element that holds it.
func Write(w io.Writer, m *view.Model) error {
	data, err := json.Marshal(m) // escapes <, > and & for HTML
	if err != nil {
		return err
	}
	title := "hypercase view: " + m.Rev.Name
	if m.Changes != nil {
		title = "hypercase view: " + m.Changes.Base.Name + " to " + m.Rev.Name
	}
	var b strings.Builder
	b.WriteString(`<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>` + html.EscapeString(title) + `</title>
<style>
` + style + `</style>
</head>
<body>
<header id="top"></header>
<main id="app">
<section id="matrix-pane" aria-label="Hypercases"><div id="filters"></div><div id="matrix"></div><div id="legend"></div></section>
<aside id="detail-pane" aria-label="Selected"><div id="detail"></div></aside>
</main>
<noscript><p>The page renders its model with a script, which this browser doesn't run. hypercase view -json writes the model as JSON.</p></noscript>
<script type="application/json" id="` + ModelID + `">`)
	b.Write(data)
	b.WriteString(`</script>
<script>
` + script + `</script>
</body>
</html>
`)
	_, err = io.WriteString(w, b.String())
	return err
}
