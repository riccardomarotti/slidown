-- Slidown's theme resolution happens inside Pandoc so standard YAML metadata
-- is interpreted by Pandoc itself, not by a second, partial YAML parser.
local selected = os.getenv("SLIDOWN_THEME_SELECTION") or "document"
local directory = os.getenv("SLIDOWN_THEME_DIRECTORY") or ""

local builtin = {
  white = true, black = true, league = true, beige = true, sky = true,
  night = true, serif = true, simple = true, solarized = true, blood = true,
  moon = true, dracula = true, ["black-contrast"] = true, ["white-contrast"] = true
}

function Meta(meta)
  local theme = selected
  if theme == "document" then
    theme = meta.theme and pandoc.utils.stringify(meta.theme) or "white"
  end

  local name = theme:match("^custom:([A-Za-z0-9_-]+)$")
  if name and #name <= 80 then
    if directory == "" then
      error("Slidown: user theme directory is unavailable")
    end
    local path = directory .. "/" .. name .. ".css"
    local file = io.open(path, "r")
    if not file then
      error("Slidown: custom theme not found: " .. name)
    end
    file:close()
    meta.theme = pandoc.MetaString("white")
    -- The imported theme is an overlay on white; preserve additional
    -- document CSS and append the selected theme after it.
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
  return meta
end
