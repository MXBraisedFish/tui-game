function Init(ctx) end
function HandleEvent(e)
  if e.type=="action" and e.data.state=="pressed" then
    local sum=0
    for i=1,500000 do sum=sum+i end
    draw.text(0,0,tostring(sum))
  end
end
function Update(dt) end
function UpdateFrame(dt,alpha) end
function Render() draw.text(1,1,"QA deliberate instruction limit: Q") end
