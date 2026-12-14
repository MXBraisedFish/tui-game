"""Build portable data overlays. Run from a development machine only."""
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZIP_DEFLATED
import qa

out=qa.HOME/'cases'
out.mkdir(exist_ok=True)
qa.make(qa.HOME/'overlay','all')
for case in ('bad','fault','packs1','packs100','packs500','stress'):
    with TemporaryDirectory() as folder:
        root=Path(folder)
        qa.make(root,case)
        with ZipFile(out/(case+'.zip'),'w',compression=ZIP_DEFLATED) as z:
            for p in sorted(root.rglob('*')):
                if p.is_file():z.write(p,p.relative_to(root).as_posix())
        with ZipFile(out/(case+'.zip')) as z:
            assert z.testzip() is None
            print(case,len(z.namelist()))
