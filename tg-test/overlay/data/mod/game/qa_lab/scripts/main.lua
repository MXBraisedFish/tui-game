local level, updates, frames, renders = 1, 0, 0, 0
local enters, leaves, lost, gained, raw, hits = 0, 0, 0, 0, 0, 0
local last, frozen, saved = "-", "-", "-"
local rates = {60, 240, math.POSITIVE_INFINITE, 1, 30}
local rate, changes, remaining, next_change = 1, 0, 0, 0
local fx, mode, surface, hit, lower, box, field = 0, 0
local sizes = {0, 8, 16, 32, 64, 100}
local passing, grid, child, inner = true, false

function Init(ctx)
  if ctx.continue_data then
    level = ctx.continue_data.level
    saved = "RESTORED " .. level
  end
  mouse.enable_mouse_event()
  surface = slice.create(20, 3, {event_passthrough = true})
  hit = widget.hitbox.create(24, 3, {drag_event=true, hover_move_event=true, event_passthrough=true})
  lower = widget.hitbox.create(30, 3, {drag_event=true, hover_move_event=true})
  box = widget.scrollbox.create(20, 3)
  child = widget.scrollbox.create(13, 2)
  inner = widget.hitbox.create(11, 6, {drag_event=true,hover_move_event=true})
  field = widget.input.create(30, 1, {text="IME"})
end

local function cycle()
  rate = rate % #rates + 1
  frame.set_target_fps(rates[rate])
  changes = changes + 1
end

function HandleEvent(e)
  local d = e.data
  if e.type == "overlay" then
    if d.started then
      enters = enters + 1
      frozen = updates .. "/" .. frames .. "/" .. renders
    else
      leaves = leaves + 1
      frozen = frozen .. " -> " .. updates .. "/" .. frames .. "/" .. renders
    end
  elseif e.type == "focus" then
    if d.gained then gained = gained+1 else lost = lost+1 end
  elseif e.type == "widget_input" then
    if d.kind == "focus_requested" then widget.input.focus(field)
    elseif d.kind == "blur_requested" or d.kind == "submitted" then widget.input.blur() end
  elseif e.type == "mouse" then
    raw = raw + 1
  elseif e.type == "hitbox" then
    hits = hits + 1
    last = d.id .. " " .. d.kind .. " " .. d.relative_x .. "," .. d.relative_y
  elseif e.type == "action" and d.state == "pressed" then
    local a = d.action
    if a == "advance" then level = level + 1
    elseif a == "store" then game.save_game() saved = "REQUEST " .. level
    elseif a == "quit" then game.exit_game()
    elseif a == "rate" then cycle()
    elseif a == "batch" then changes,remaining,next_change=0,100,updates
    elseif a == "effectsize" then fx=(fx+1)%#sizes
    elseif a == "mode" then mode=(mode+1)%4
    elseif a == "grid" then grid=not grid
    elseif a == "pass" then
      passing = not passing
      slice.set(surface,{event_passthrough=passing})
      widget.hitbox.set(hit,{event_passthrough=passing})
    end
  end
end

function Update(dt)
  updates=updates+1
  if remaining>0 and updates>=next_change then
    cycle()
    remaining=remaining-1
    next_change=updates+60
  end
end

function UpdateFrame(dt, alpha) frames=frames+1 end

function Render()
  renders=renders+1
  if grid then
    for y=0,127 do
      local x=(y*31+frames)%128
      draw.text(0,y,string.rep(".",x).."#"..string.rep(".",127-x))
    end
    draw.text(0,0,"QA 128x128 / G return")
    return
  end
  draw.text(0,0,"A                  QA 64 x 20                                  B")
  draw.text(1,1,"N level "..level.."    S save "..saved.."    Q exit")
  draw.text(1,2,"U / UF / R   "..updates.." / "..frames.." / "..renders)
  draw.text(1,3,"Overlay + / - "..enters.."/"..leaves.."   Focus - / + "..lost.."/"..gained)
  draw.text(1,4,frozen)
  local label = rate==3 and "INF" or tostring(rates[rate])
  draw.text(1,5,"F fps "..label.."   B auto100   changed "..changes.." left "..remaining)
  draw.text(1,6,"E size "..sizes[fx+1].."   M mode "..mode.."   P pass "..tostring(passing))
  draw.text(1,7,"mouse "..raw.."  hit "..hits.."  "..last)
  draw.text(1,8,"[base -----------------------]")
  widget.hitbox.draw(lower,1,8)
  slice.draw(surface,6,8)
  for i=0,2 do draw.text(0,i,"[upper 20 x 3      ]",{slice_id=surface,fg=color.GREEN}) end
  widget.hitbox.draw(hit,-2,0,{slice_id=surface})
  widget.scrollbox.draw(box,36,8)
  for i=0,14 do draw.text(0,i,"Row "..i,{slice_id=box}) end
  widget.scrollbox.draw(child,6,0,{slice_id=box})
  for i=0,5 do draw.text(0,i,"Drag "..i,{slice_id=child}) end
  widget.hitbox.draw(inner,0,0,{slice_id=child})
  widget.input.draw(field,1,12)
  draw.text(1,13,"中文 é 👨‍👩‍👧‍👦 👍🏽 🇨🇳   ABC 012345")
  draw.text(1,14,"f%<fg:red>RED <fg:green>GREEN</fg> RED</fg> END")
  draw.text(1+frames%56,16,"####",{fg=color.YELLOW})
  draw.text(1,17,"G grid 128x128 / tick "..updates)
  draw.text(0,19,"C                                                              D")
  local size=sizes[fx+1]
  if size>0 then
    for y=20,size-1 do draw.text(0,y,string.rep(".",size)) end
    effect.effect(0,0,size,size,{process=function(cell)
      if mode==1 then cell.fg=color.GREEN
      elseif mode==2 then cell.x=cell.x+1
      elseif mode==3 and cell.y>=8 then cell.x=-1 end
      return cell
    end})
  end
end

function SaveGame() return {level=level, note="QA", nested={level=999}} end

