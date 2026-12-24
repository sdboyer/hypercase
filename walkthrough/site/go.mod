module github.com/sdboyer/hypercase/walkthrough/site

go 1.27.0

replace github.com/sdboyer/hypercase => ../..

replace github.com/sdboyer/hypercase/walkthrough/sheets => ../sheets

require (
	github.com/sdboyer/hypercase v0.0.0
	github.com/sdboyer/hypercase/walkthrough/sheets v0.0.0
	github.com/yuin/goldmark v1.8.7
)

require (
	github.com/alecthomas/chroma/v2 v2.27.0 // indirect
	github.com/dlclark/regexp2/v2 v2.2.1 // indirect
	github.com/google/go-cmp v0.7.0 // indirect
	github.com/rogpeppe/go-internal v1.16.0 // indirect
	github.com/sdboyer/jenny v0.0.0-20261208170803-6ed1519f145d // indirect
	golang.org/x/sync v0.24.0 // indirect
	golang.org/x/tools v0.52.0 // indirect
)
