# Stable, independently reviewed expectations for the unfiltered command panel.
$script:appRows = @('app.settings','app.toggle-theme','app.guide','translate.open','ocr.translate','capture.annotate','capture.screen','capture.custom','capture.regions','capture.multiple','image.open','history.images','history.clipboard','pin.image','app.quit')
# 124 DIP for the insets, search and keyboard hints, then 52 per row.
$script:panelInitialHeight = [Math]::Min(800,(124 + 52 * $appRows.Count))
