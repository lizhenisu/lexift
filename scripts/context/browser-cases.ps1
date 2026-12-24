# Pure synthetic inputs. Nothing in this file opens applications, sockets,
# native UIA providers or clipboard handles.
function Get-BrowserFixture {
    param([ValidateSet('Article','Code','Input','Textarea','Empty','Password','Focus','Frames','Pdf')][string]$Name)
    $text=switch ($Name) {
        'Article' {'段落 SEL-7K3-Article β'}
        'Code' {"const tag = 'SEL-7K3-Code';`n  return tag + 2;"}
        'Input' {'  SEL-7K3-Input β🚀  '}
        'Textarea' {"SEL-7K3-First`n`n第二行 β🚀"}
        'Empty' {'SEL-7K3-Empty'}
        'Password' {'SEL-7K3-Private'}
        'Focus' {'SEL-7K3-FirstField'}
        'Pdf' {'SEL-7K3-PDF'}
        'Frames' {'SEL-7K3-Sibling-1'}
    }
    $second=if ($Name -eq 'Focus') {'SEL-7K3-NextField'} else {''}
    return [ordered]@{kind=$Name.ToLowerInvariant(); text=$text; second=$second}
}

function New-SelectionFrames {
    param([ValidatePattern('^LexiftSource-[a-f0-9]{32}$')][string]$Title)
    # No external navigations, scripts in child frames or forms. Two sibling
    # read-only selections must never be mistaken for a PDF's mirrored range.
    $page=@'
<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-__ID__'; base-uri 'none'; form-action 'none'; connect-src 'none'; frame-src about:; object-src 'none'">
</head><body><script nonce="__ID__">
"use strict";
const frames = [], prefix = "__ID__-";
let armed = false, blocked = false;
function mark(tag) { if (!blocked) document.title = prefix + tag + "-0-clear"; }
function reject(event) {
  if (event) event.preventDefault();
  blocked = true;
  document.title = prefix + "blocked";
}
function guard(doc) {
  for (const e of ["copy","cut","paste"]) doc.addEventListener(e,reject,true);
  doc.addEventListener("keydown", e => {
    if (e.ctrlKey && ["KeyC","KeyX","KeyV","Insert"].includes(e.code)) reject(e);
  },true);
}
guard(document);
function verify() {
  if (!document.hasFocus() || !frames[1].contentDocument.hasFocus()) return reject();
  for (const [i,f] of frames.entries()) {
    const s=f.contentWindow.getSelection();
    if (s.rangeCount !== 1 || s.toString() !== "SEL-7K3-Sibling-" + i ||
        f.getBoundingClientRect().width < 180) return reject();
  }
  mark("ready");
}
function begin(left) {
  if (!document.hasFocus()) {
    if (!left) return reject();
    setTimeout(()=>begin(left-1),40);
    return;
  }
  for (const f of frames) {
    guard(f.contentDocument);
    const text=f.contentDocument.querySelector("p").firstChild;
    const range=f.contentDocument.createRange();
    range.selectNodeContents(text);
    const sel=f.contentWindow.getSelection();
    sel.removeAllRanges(); sel.addRange(range);
  }
  const focus=frames[1].contentWindow;
  focus.focus();
  focus.addEventListener("blur",()=>{if(armed)mark("away");});
  focus.addEventListener("focus",()=>{if(armed)requestAnimationFrame(verify);});
  armed=true;
  verify();
}
let loaded=0;
for (const i of [0,1]) {
  const f=document.createElement("iframe");
  f.width=245; f.height=108;
  f.sandbox="allow-same-origin";
  f.addEventListener("load",()=>{ if(++loaded===2)requestAnimationFrame(()=>begin(100)); },{once:true});
  f.srcdoc="<p>SEL-7K3-Sibling-"+i+"</p>";
  frames.push(f); document.body.appendChild(f);
}
</script></body></html>
'@
    return $page.Replace('__ID__',$Title)
}

function New-SelectionHtml {
    param([string]$Name,[ValidatePattern('^LexiftSource-[a-f0-9]{32}$')][string]$Title)
    $spec=Get-BrowserFixture $Name
    if ($spec.kind -ceq 'frames') {return New-SelectionFrames $Title}
    if ($spec.kind -ceq 'pdf') {throw 'not an HTML case'}
    $json=ConvertTo-Json -InputObject $spec -Compress -EscapeHandling EscapeHtml
    $template=@'
<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-__ID__'; base-uri 'none'; form-action 'none'; connect-src 'none'; frame-src 'none'; object-src 'none'">
</head><body><script nonce="__ID__">
"use strict";
const sample = __SPEC__;
const prefix = "__ID__-";
let failed = false, armed = false, phase = 0, pending = false;
const state = tag => { if (!failed) document.title = prefix + tag + "-" + phase + "-clear"; };
function refuse(event) {
  if (event) event.preventDefault();
  failed = true;
  document.title = prefix + "blocked";
}
// Sticky failure. A subsequent focus change cannot hide a copy event.
for (const event of ["copy","cut","paste"]) document.addEventListener(event, refuse, true);
window.addEventListener("keydown", e => {
  if (e.ctrlKey && ["KeyC","KeyX","KeyV","Insert"].includes(e.code)) refuse(e);
}, true);
const nodes = [];
function create(kind, content) {
  const article = kind === "article", code = kind === "code";
  const element = document.createElement(article ? "article" : code ? "pre" : kind === "textarea" ? "textarea" : "input");
  const guarded = "AA" + content + "BB";
  element.tabIndex = 0;
  element.spellcheck = false;
  let text;
  if (article || code) {
    text = document.createTextNode(guarded);
    const container = document.createElement(article ? "p" : "code");
    container.appendChild(text);
    element.appendChild(container);
  } else {
    if (kind === "password") element.type = "password";
    element.autocomplete = "off";
    if (kind === "textarea") { element.rows = 6; element.cols = 48; }
    else element.size = 48;
    element.value = guarded;
  }
  document.body.appendChild(element);
  const start = 2, end = start + (kind === "empty" ? 0 : content.length);
  function select() {
    if (text) {
      const range = document.createRange();
      range.setStart(text, start);
      range.setEnd(text, end);
      const ranges = window.getSelection();
      ranges.removeAllRanges();
      ranges.addRange(range);
    } else element.setSelectionRange(start, end);
  }
  function exact() {
    if (!document.hasFocus() || document.activeElement !== element) return false;
    if (!text) return element.selectionStart === start && element.selectionEnd === end;
    const ranges = window.getSelection();
    return ranges.rangeCount === 1 && ranges.anchorNode === text && ranges.focusNode === text &&
           ranges.anchorOffset === start && ranges.focusOffset === end;
  }
  nodes.push({element,select,exact});
}
function verify() {
  if (!nodes[phase].exact()) return refuse();
  state("ready");
}
create(sample.kind, sample.text);
if (sample.second) {
  create("textarea", sample.second);
  // The physical Tab is sent by the guarded parent only after the first
  // preview closes. Select once on this transition, never on focus return.
  nodes[1].element.addEventListener("focus", () => {
    if (phase !== 0 || !armed) return refuse();
    phase = 1;
    pending = true;
    requestAnimationFrame(() => {
      nodes[1].select();
      pending = false;
      verify();
    });
  }, {once:true});
}
window.addEventListener("blur", () => {
  if (armed && !pending) state("away");
});
window.addEventListener("focus", () => {
  if (armed && !pending) requestAnimationFrame(verify);
});
function start(left) {
  if (!document.hasFocus()) {
    if (!left) return refuse();
    setTimeout(() => start(left-1), 40);
    return;
  }
  nodes[0].element.focus();
  nodes[0].select();
  armed = true;
  verify();
}
requestAnimationFrame(() => start(100));
</script></body></html>
'@
    return $template.Replace('__ID__',$Title).Replace('__SPEC__',$json)
}

function New-SelectionPdf {
    param([ValidatePattern('^LexiftSource-[a-f0-9]{32}$')][string]$Title)
    # One uncompressed text stream with a standard Type 1 font. No actions,
    # scripts, forms, links, attachments, annotations or external resources.
    $token=(Get-BrowserFixture Pdf).text
    if ($token -cnotmatch '^[A-Z0-9-]{1,32}$') {throw 'invalid PDF literal'}
    $stream="BT /F1 18 Tf 72 670 Td ($token) Tj ET`n"
    $objects=@(
        '<< /Type /Catalog /Pages 2 0 R >>'
        '<< /Type /Pages /Kids [3 0 R] /Count 1 >>'
        '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>'
        "<< /Length $($stream.Length) >>`nstream`n$($stream)endstream"
        '<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>'
        "<< /Title ($Title-pdf) >>"
    )
    $pdf=[Text.StringBuilder]::new("%PDF-1.4`n")
    $entries=[Text.StringBuilder]::new("xref`n0 7`n0000000000 65535 f `n")
    for ($index=0;$index -lt $objects.Length;++$index) {
        [void]$entries.Append($pdf.Length.ToString('D10',[Globalization.CultureInfo]::InvariantCulture)+" 00000 n `n")
        [void]$pdf.Append("$($index+1) 0 obj`n$($objects[$index])`nendobj`n")
    }
    $offset=$pdf.Length
    [void]$pdf.Append($entries.ToString())
    [void]$pdf.Append("trailer`n<< /Size 7 /Root 1 0 R /Info 6 0 R >>`nstartxref`n$offset`n%%EOF`n")
    return ,([Text.Encoding]::ASCII.GetBytes($pdf.ToString()))
}

function Test-BrowserFixtures {
    $stamp='LexiftSource-'+'a'*32
    $seen=[Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($kind in 'Article','Code','Input','Textarea','Empty','Password','Focus') {
        $html=New-SelectionHtml $kind $stamp
        $match=[regex]::Match($html,'const sample = (\{[^\r\n]+\});')
        if (!$match.Success -or !$html.Contains("script-src 'nonce-$stamp'") -or
            !$html.Contains("default-src 'none'") -or !$html.Contains("connect-src 'none'") -or
            $html -match 'https?:|file:|<iframe|<form|XMLHttpRequest|fetch\(|navigator\.|clipboardData|window\.open') {
            throw 'unexpected browser fixture capabilities'
        }
        $data=ConvertFrom-Json -InputObject $match.Groups[1].Value
        $spec=Get-BrowserFixture $kind
        if ($data.kind -cne $kind.ToLowerInvariant() -or $data.text -cne $spec.text -or
            $data.second -cne $spec.second -or !$seen.Add($spec.text) -or !$spec.text.Contains('SEL-7K3') -or
            $spec.text.Contains("`n") -ne ($kind -in 'Code','Textarea') -or
            ([bool]$spec.second) -ne ($kind -eq 'Focus')) {throw 'bad browser sample'}
        if ($spec.second -and !$seen.Add($spec.second)) {throw 'duplicated focus sample'}
    }
    $siblings=New-SelectionHtml Frames $stamp
    if ($siblings -match 'https?:|file:|<form|XMLHttpRequest|fetch\(|navigator\.|clipboardData|window\.open|allow-scripts' -or
        !$siblings.Contains('f.sandbox="allow-same-origin"') -or !$siblings.Contains('f.srcdoc="<p>SEL-7K3-Sibling-') -or
        !$siblings.Contains("script-src 'nonce-$stamp'") -or !$siblings.Contains("frame-src about:") -or
        !$siblings.Contains("connect-src 'none'") -or !$siblings.Contains('guard(f.contentDocument)')) {
        throw 'bad embedded document fixture'
    }
    $bytes=New-SelectionPdf $stamp
    $pdf=[Text.Encoding]::ASCII.GetString($bytes)
    $xref=$pdf.IndexOf("xref`n",[StringComparison]::Ordinal)
    $stream=[regex]::Match($pdf,'/Length (\d+) >>\nstream\n([^\n]+\n)endstream')
    if ($xref -lt 0 -or !$pdf.EndsWith("startxref`n$xref`n%%EOF`n",[StringComparison]::Ordinal) -or
        !$stream.Success -or [int]$stream.Groups[1].Value -ne $stream.Groups[2].Value.Length -or
        !$stream.Groups[2].Value.Contains("($((Get-BrowserFixture Pdf).text)) Tj") -or
        $pdf -match '/(OpenAction|Action|AA|JS|JavaScript|Launch|Link|URI|Annot|Filespec|Embedded|AcroForm)') {
        throw 'invalid static PDF'
    }
    $table=$pdf.Substring($xref).Split("`n")
    for ($index=1;$index -le 6;++$index) {
        $entry=$table[$index+2]
        if ($entry -cnotmatch '^(\d{10}) 00000 n $' -or
            !$pdf.Substring([int]$Matches[1]).StartsWith("$index 0 obj`n",[StringComparison]::Ordinal)) {
            throw 'wrong PDF object offset'
        }
    }
    $rejected=0
    foreach ($bad in 'private','../path',($stamp+'-extra'),($stamp+'<script>')) {
        try {[void](New-SelectionHtml Article $bad)} catch {$rejected++}
        try {[void](New-SelectionPdf $bad)} catch {$rejected++}
    }
    if ($rejected -ne 8) {throw 'unguarded document identifier'}
}
