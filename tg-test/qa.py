"""Build isolated QA deployments using Python 3.10+ and the standard library."""
from pathlib import Path
import argparse, datetime, hashlib, json, math, os, shutil, struct, sys, time, wave
HOME=Path(__file__).resolve().parent
T=HOME/'templates'
GAME=Path('data/mod/game/qa_lab')
def write(p,data):
    p.parent.mkdir(parents=True,exist_ok=True)
    if not isinstance(data,str):
        data=json.dumps(data,ensure_ascii=False,indent=2)
    p.write_bytes((data+'\n').encode('utf8'))
def read(p):
    return json.loads(p.read_text(encoding='utf-8-sig'))
def assets(root,kind,ident,name):
    p=root/'data/mod'/kind/ident
    write(p/'package.json',dict(mod_id=ident,manifest_version=[1],type=kind,version='1.0.0',version_code=1,api_version='1.0'))
    write(p/'display.json',dict(title=name,description='Local QA / '+ident,author='QA é 中文 👍🏽'))
    return p
def lab(root):
    p=assets(root,'game','qa_lab','QA Lab')
    write(p/'display.json',dict(title='QA Lab',description='Local QA',author='QA 中文 é 👍🏽',icon=dict(type='text',path='ui/icon.txt')))
    write(p/'assets/ui/icon.txt','LAB')
    name=dict(type='i18n',key='name',callback='QA Lab')
    write(p/'game.json',dict(name=name,detail='N +1 | S save | Q quit | F fps | B x100 | P pass | E size | M mode',command='qa_lab',entry='main',min_width=64,min_height=20,mouse=True,target_fps=60,save_game=True,language=['zh_cn','en_us']))
    for lang,title in [('zh_cn','QA 实验室'),('en_us','QA Lab')]:
        write(p/f'assets/language/{lang}/package/game.json',dict(name=title))
    write(p/'actions.json',{a:dict(description='QA '+a,keys=[[k]],lock=False) for a,k in zip('advance store quit rate batch effectsize mode pass grid'.split(),'nsqfbempg')})
    write(p/'scripts/main.lua',(T/'game.lua').read_text(encoding='utf8'))
    for mark,fps,color in [('A',30,'GREEN'),('B',60,'YELLOW')]:
        ident='qa_saver_'+mark.lower()
        p=assets(root,'screensaver',ident,'QA Saver '+mark)
        write(p/'screensaver.json',dict(name='QA Saver '+mark,command=ident,entry='main',target_fps=fps))
        write(p/'scripts/main.lua',(T/'saver.lua').read_text(encoding='utf8').replace('@ID@',mark).replace('@FPS@',str(fps)).replace('@COLOR@',color))
def pack(root,i,kind):
    ident=f'qa_{kind}_{i:03d}'
    name=f'QA {kind} {i:03d} 中文 é 👨‍👩‍👧‍👦 👍🏽 🇨🇳'
    p=assets(root,kind,ident,name)
    config=dict(name=name,command=ident,entry='main')
    if kind=='game':config.update(detail=ident,language=['en_us','zh_cn'])
    write(p/(kind+'.json'),config)
    if kind=='game':
        write(p/'actions.json',{'quit':{'description':'Return','keys':[['q']]}})
    write(p/'scripts/main.lua',(T/'small.lua').read_text(encoding='utf8').replace('@NAME@',ident).replace('@QUIT@','if e.type=="action" and e.data.state=="pressed" then game.exit_game() end' if kind=='game' else ''))
def photo(root,i):
    s=f'QA {i:04d}'
    style=dict(fg='green',bg=None,bold=False,italic=False,underline=False,strike=False,reverse=False,dim=False)
    dim=dict(width=len(s),height=1)
    write(root/f'data/cache/screenshot/QA_{i:04d}_中文_é_👍🏽.json',dict(schema_version=1,timestamp='20260101_000000_000',frame=dim,selection=dict(x=0,y=0,**dim),plain_text=s,png_path=None,rich_text=[[dict(x=j,text=c,style=style) for j,c in enumerate(s)]]))
def clip(root,i,audio=False):
    p=root/'data/cache/recording'
    p.mkdir(parents=True,exist_ok=True)
    start=datetime.datetime(2026,1,1,12,0,0,tzinfo=datetime.timezone.utc)+datetime.timedelta(seconds=10*(i if i>1 else 0))
    def stamp(t):return t.isoformat(timespec='milliseconds').replace('+00:00','Z')
    s=f'QA {i:03d}'
    doc=dict(schema_version=1,started_at=stamp(start),finished_at=stamp(start+datetime.timedelta(seconds=3)),frame_rate=30,canvas=dict(max_width=len(s),max_height=1),duration_us=dict(active=3000000,paused=0,wall=3000000),palette=[dict(text=c,foreground=dict(type='rgb',value=[95,215,105]),background=None,flags=0,continuation=False) for c in s],initial=dict(width=len(s),height=1,rows=[[[1,j] for j in range(len(s))]]),events=[])
    if audio:
        name=start.astimezone().strftime('%Y%m%d_%H%M%S_000.audio.wav')
        doc['audio']=dict(file=name,codec='pcm_s16le',sample_rate=44100,channels=2,duration_us=3000000)
        if not (p/name).exists():
            with wave.open(str(p/name),'wb') as w:
                w.setparams((2,2,44100,0,'NONE','not compressed'))
                w.writeframes(b''.join(struct.pack('<hh',*([int(1400*math.sin(2*math.pi*440*j/44100)) if j%44100<11025 else 0]*2)) for j in range(132300)))
    write(p/f'QA_{i:03d}.json',doc)
def media(root):
    photo(root,1)
    for i in range(3):clip(root,i,True)
def make(root,case):
    if case=='clean':return
    if case in ('lab','media','all','bad','fault'):lab(root)
    if case in ('all','media','bad'):media(root)
    if case=='bad':
        for folder in ['screenshot','recording']:
            p=root/'data/cache'/folder
            write(p/'QA_bad.json','{"broken":')
            write(p/'QA_wrong_version.json',{'schema_version':999})
        write(root/'data/profiles/display_settings.json','{"broken":')
    if case=='fault':
        pack(root,1,'game')
        write(root/'data/mod/game/qa_game_001/scripts/main.lua',(T/'fault.lua').read_text(encoding='utf8'))
    if case.startswith('packs'):
        for i in range(int(case[5:])):pack(root,i,'game')
        for i in range(20):pack(root,i,'screensaver')
    if case=='stress':
        for i in range(1000):photo(root,i)
        for i in range(100):clip(root,i)
        for i in range(1000):write(root/f'data/cache/QA 空格 中文/分组{i%10}/{i}.txt',str(i))
def guard(root):
    if not (root/'.qa-copy').is_file() or (root/'.qa-copy').read_text().strip()!=str(root):raise SystemExit('Not an isolated QA copy')
    for folder,dirs,files in os.walk(root):
        for name in dirs+files:
            p=Path(folder)/name
            if p.is_symlink() or getattr(p.lstat(),'st_file_attributes',0)&1024:raise SystemExit('Link rejected: '+str(p))
def main():
    sys.stdout.reconfigure(encoding='utf-8')
    ap=argparse.ArgumentParser()
    ap.add_argument('case',choices='clean lab media all bad fault packs1 packs100 packs500 stress hot broken repair hash churn'.split())
    ap.add_argument('destination',type=Path)
    ap.add_argument('--source',type=Path,default=Path('E:/Code/tg-test'))
    a=ap.parse_args()
    root=a.destination.resolve()
    if a.case in ('hash','hot','broken','repair','churn'):
        guard(root)
        if a.case=='churn':
            cache=root/'data/cache'
            if not (cache/'recording/QA_099.json').is_file():raise SystemExit('Use a stress copy')
            for kind in ('screenshot','recording'):
                folder=cache/kind
                if any(folder.glob('LIVE_*')):raise SystemExit('Use a fresh stress copy')
            for i in range(100):
                for kind in ('screenshot','recording'):
                    folder=cache/kind
                    source=next(folder.glob(f'QA_{i:04d}_*.json')) if kind=='screenshot' else folder/f'QA_{i:03d}.json'
                    stage=folder/'LIVE_stage.tmp'
                    with stage.open('xb') as output:output.write(source.read_bytes())
                    stage.replace(folder/'LIVE_now.json')
                    if i%10==0:shutil.copyfile(source,folder/f'LIVE_{i:02d}.json')
                    if i%10==5:(folder/f'LIVE_{i-5:02d}.json').unlink()
                time.sleep(.1)
            return
        if a.case=='hash':
            for f in sorted((root/'data').rglob('*')):
                if f.is_file():
                    with f.open('rb') as stream:
                        h=hashlib.sha256()
                        for chunk in iter(lambda:stream.read(1048576),b''):h.update(chunk)
                    print(h.hexdigest(),f.relative_to(root))
            return
        p=root/GAME
        if not (p/'game.json').is_file():raise SystemExit('Use a lab copy')
        if a.case=='broken':write(p/'package.json','{"broken":')
        elif a.case=='repair':lab(root)
        else:
            for i in range(1,101):
                title=f'QA HOT {i:03d} 中文 é 👍🏽 ' + 'long '*10
                for lang in ('zh_cn','en_us'):
                    write(p/f'assets/language/{lang}/package/game.json',{'name':title})
                write(p/'assets/ui/icon.txt',str(i))
                write(p/'display.json',dict(title=title,description=str(i),author='QA',icon=dict(type='text',path='ui/icon.txt')))
                actions=read(p/'actions.json')
                actions['advance']['keys']=[['j' if i%2==0 else 'n']]
                write(p/'actions.json',actions)
                time.sleep(.04)
        return
    src=a.source.resolve(strict=True)
    if root.exists() or src in root.parents:raise SystemExit('Choose a NEW directory outside source')
    if not (src/'tg.exe').is_file():raise SystemExit('Missing tg.exe')
    root.mkdir(parents=True)
    shutil.copy2(src/'tg.exe',root)
    for d in ['assets','scripts','system']:shutil.copytree(src/d,root/d)
    if a.case!='clean':
        write(root/'.qa-copy',str(root))
        make(root,a.case)
    print(root/'tg.exe')
if __name__=='__main__':main()
