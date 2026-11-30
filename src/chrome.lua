-- Called by the theme filter after resolving its CSS and optional metadata.
-- Text is always escaped, never treated as executable markup.
local function text(value)
  if value == nil or value == false then return "" end
  if type(value) == "string" or type(value) == "number" then return tostring(value) end
  -- YAML strings are parsed as Markdown inlines by Pandoc. stringify()
  -- silently discards raw HTML inlines (e.g. "R&D <Company>"). Keep those
  -- characters as literal text; escape() below makes them inert in HTML.
  local kind = pandoc.utils.type(value)
  if kind == "Inlines" then
    local parts = {}
    for _, inline in ipairs(value) do parts[#parts + 1] = text(inline) end
    return table.concat(parts)
  elseif kind == "Inline" then
    if value.tag == "RawInline" then return value.text end
    if value.tag == "Space" or value.tag == "SoftBreak" or value.tag == "LineBreak" then return " " end
    if value.content then return text(value.content) end
  end
  return pandoc.utils.stringify(value)
end

local function escape(value)
  return (text(value):gsub("&", "&amp;"):gsub("<", "&lt;"):gsub(">", "&gt;")
    :gsub('"', "&quot;"):gsub("'", "&#39;"))
end

local function attr(name, value)
  return ' ' .. name .. '="' .. escape(value) .. '"'
end

local function bounded(value, low, high, default)
  local n = tonumber(text(value))
  if n and n >= low and n <= high then return math.floor(n) end
  return default
end

local function logo_path(value, root)
  local path = text(value)
  if path == "" or not root or path:match("^/") or path:match("^%a[%w+%.%-]*:") then return path end
  return root .. "/" .. path
end

local function render_band(band, kind, root)
  if not band or band == false or type(band) ~= "table" or band.enabled == false then return "" end
  local logo = logo_path(band.logo, root)
  local left, center, right = text(band.left), text(band.center), text(band.right)
  if logo == "" and left == "" and center == "" and right == "" then return "" end
  local position = text(band.logo_position)
  if position ~= "center" and position ~= "right" then position = "left" end
  local color = text(band.color)
  if not (color:match("^#%x%x%x%x%x%x$") or color:match("^#%x%x%x%x%x%x%x%x$")) then color = "" end
  local result = '<div class="slidown-band slidown-' .. kind .. '"' ..
    attr("data-kind", kind) ..
    attr("data-hide-first", band.hide_first == true and "true" or "false") ..
    attr("data-separator", band.separator == false and "false" or "true") ..
    attr("data-size", tostring(bounded(band.font_size, 10, 40, 18))) ..
    attr("data-inset", tostring(bounded(band.inset, 0, 100, 24))) ..
    attr("data-color", color) .. '>'
  for _, cell in ipairs({{"left", left}, {"center", center}, {"right", right}}) do
    result = result .. '<div class="slidown-band-cell slidown-band-' .. cell[1] .. '">'
    if logo ~= "" and cell[1] == position then
      result = result .. '<img class="slidown-band-logo"' .. attr("src", logo) .. ' alt="">'
    end
    result = result .. '<span class="slidown-band-text">' .. escape(cell[2]) .. '</span></div>'
  end
  return result .. '</div>'
end

function slidown_chrome(meta, saved, theme_root)
  saved = saved or {}
  local document = meta.slidown
  if document == false then return end
  if type(document) ~= "table" then document = {} end
  -- A document-level band replaces that entire theme band. Explicit false
  -- disables it. Theme-relative logos resolve from the installed CSS folder.
  local function choose(kind)
    if document[kind] ~= nil then
      return render_band(document[kind], kind, nil)
    end
    return render_band(saved[kind], kind, theme_root)
  end
  local bands = choose("header") .. choose("footer")
  if bands == "" then return end

  local author = meta.author
  if author and pandoc.utils.type(author) == "List" then
    local authors = {}
    for _, item in ipairs(author) do authors[#authors+1] = text(item) end
    author = table.concat(authors, ", ")
  end
  local html = '<div id="slidown-chrome-config" hidden style="display:none"' ..
    attr("data-title", meta.title) .. attr("data-author", author) ..
    attr("data-date", meta.date) .. '>' .. bands .. '</div>'
  local includes = pandoc.MetaList({})
  if meta["include-before"] then
    if pandoc.utils.type(meta["include-before"]) == "List" then
      for _, item in ipairs(meta["include-before"]) do includes:insert(item) end
    else
      includes:insert(meta["include-before"])
    end
  end
  includes:insert(pandoc.MetaBlocks({pandoc.RawBlock("html", html)}))
  meta["include-before"] = includes
  -- Reserve room outside the logical slide. Do not reduce a larger margin
  -- already specified by the author.
  local margin = tonumber(text(meta.margin)) or 0
  meta.margin = pandoc.MetaString(tostring(math.max(margin, 0.22)))
  return true
end
