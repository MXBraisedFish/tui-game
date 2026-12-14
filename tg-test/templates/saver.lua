local updates, frames, renders, starts, stops = 0,0,0,0,0
function Init(ctx) end
function Update(dt) updates=updates+1 end
function UpdateFrame(dt,alpha) frames=frames+1 end
function HandleEvent(event)
  if event.type=="overlay" then
    if event.data.started then starts=starts+1 else stops=stops+1 end
  end
end
function Render()
  renders=renders+1
  draw.text(1,1,"QA SAVER @ID@  @FPS@ FPS", {fg=color.@COLOR@})
  draw.text(1,2,"U/UF/R "..updates.."/"..frames.."/"..renders)
  draw.text(1,3,"overlay "..starts.."/"..stops)
  draw.text(1+frames%25,5,"@ID@@ID@@ID@",{fg=color.@COLOR@})
end
