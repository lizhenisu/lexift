# Stable, independently reviewed expectations for the unfiltered command panel.
$script:appRows = @('app.settings','app.toggle-theme','app.guide','translate.open','ocr.translate','app.quit')
# 124 DIP for the insets, search and keyboard hints, then 52 per row.
$script:panelInitialHeight = 124 + 52 * $appRows.Count
