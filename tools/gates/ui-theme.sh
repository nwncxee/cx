#!/usr/bin/env bash
# reaches: managed/Services/* managed/Ui/* tools/gates/*
# Enforces standardized CX UI theming and context menus: services must use CX.Ui.ContextMenu
# (instead of raw CascadeMenu) and pass a Skin? (or explicit UiChrome.FlatOnly) to chrome/tooltip draws.
cd "$(dirname "$0")/../.." || exit 2
python3 tools/gates/ui-theme.py
