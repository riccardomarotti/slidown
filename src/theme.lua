-- Slidown's theme resolution happens inside Pandoc so standard YAML metadata
-- is interpreted by Pandoc itself, not by a second, partial YAML parser.
local selected = os.getenv("SLIDOWN_THEME_SELECTION") or "document"
local directory = os.getenv("SLIDOWN_THEME_DIRECTORY") or ""
local preview = os.getenv("SLIDOWN_THEME_PREVIEW") or ""

local builtin = {
  white = true, black = true, league = true, beige = true, sky = true,
  night = true, serif = true, simple = true, solarized = true, blood = true,
  moon = true, dracula = true, ["black-contrast"] = true, ["white-contrast"] = true
}

function Meta(meta)
  local saved_chrome, theme_root
  -- A toolbar selection overrides the entire visual theme. Keep authored
  -- CSS and band overrides only when following Document (YAML).
  if selected ~= "document" or preview ~= "" then
    meta.css = nil
    meta.slidown = nil
  end
  local theme = selected
  if theme == "document" then
    theme = meta.theme and pandoc.utils.stringify(meta.theme) or "white"
  end

  local name = theme:match("^custom:([A-Za-z0-9_-]+)$")
  if preview ~= "" or (name and #name <= 80) then
    if preview == "" and directory == "" then
      error("Slidown: user theme directory is unavailable")
    end
    local path = preview ~= "" and preview or (directory .. "/" .. name .. ".css")
    local file = io.open(path, "r")
    if not file then
      error("Slidown: custom theme not found: " .. (name or path))
    end
    local first = file:read("*l") or ""
    local second = file:read("*l") or ""
    file:close()
    local json = second:match("^/%* slidown%-chrome: (.*) %*/$")
    if json then
      local ok, value = pcall(pandoc.json.decode, json, false)
      if ok and type(value) == "table" then saved_chrome = value end
    end
    theme_root = path:match("^(.*)/[^/]+$")
    -- Visual-editor themes declare a bundled base in a first-line comment.
    -- Plain imported CSS keeps the historical white base.
    local base = first:match("^/%* slidown%-base: ([a-z%-]+) %*/$")
    meta.theme = pandoc.MetaString(builtin[base] and base or "white")
    -- In Document mode append the installed theme after authored CSS.
    local styles = pandoc.MetaList({})
    if meta.css then
      if pandoc.utils.type(meta.css) == "List" then
        for _, item in ipairs(meta.css) do
          styles:insert(item)
        end
      else
        styles:insert(meta.css)
      end
    end
    styles:insert(pandoc.MetaString(path))
    meta.css = styles
  elseif builtin[theme] then
    meta.theme = pandoc.MetaString(theme)
  else
    error("Slidown: unknown Reveal.js theme: " .. theme)
  end
  local has_chrome = slidown_chrome(meta, saved_chrome, theme_root)
  -- Record the effective selection for the editor, especially when the
  -- toolbar is in Document (YAML) mode. Only validated IDs reach this point.
  local effective = preview ~= "" and pandoc.utils.stringify(meta.theme) or theme
  local headers = pandoc.MetaList({})
  if meta["header-includes"] then
    if pandoc.utils.type(meta["header-includes"]) == "List" then
      for _, item in ipairs(meta["header-includes"]) do headers:insert(item) end
    else
      headers:insert(meta["header-includes"])
    end
  end
  headers:insert(pandoc.MetaBlocks({pandoc.RawBlock("html",
    '<meta name="slidown-theme-selection" content="' .. effective .. '">')}))
  if has_chrome then
    headers:insert(pandoc.MetaBlocks({pandoc.RawBlock("html", slidown_chrome_style)}))
  end
  meta["header-includes"] = headers
  return meta
end
