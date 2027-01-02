"""Build a self-contained delta. Arguments are target ZIP, previous ZIPs and destination."""
from zipfile import ZipFile, ZIP_DEFLATED
from hashlib import sha256
from sys import argv
from pathlib import Path
def read(f):
 with ZipFile(f) as z:
  assert z.testzip() is None
  return {p.split('/',1)[1]:z.read(p) for p in z.namelist() if not p.endswith('/')}
new=read(argv[1])
bases=[read(f) for f in argv[2:-1]]
assert bases and len(argv)>3
identifiers=["Echo's Dub Lab.exe","native/EchoEngine.exe"]
def key(d):
 return ' '.join(sha256(d[p]).hexdigest() for p in identifiers)
keys=[key(d) for d in bases]
with ZipFile(argv[-1],'w',ZIP_DEFLATED,compresslevel=7) as out:
 out.writestr('_versions', '\n'.join(keys))
 for name,b in new.items():
  if any(d.get(name)!=b for d in bases):
   assert not name.startswith(('cache/','jobs/','logs/','models/','native/cuda/','tmp/','settings.json'))
   out.writestr(name,b)
with ZipFile(argv[-1]) as result:
 assert result.testzip() is None
 for d in bases:
  for name,b in new.items():
   assert (result.read(name) if name in result.namelist() else d[name])==b
 print('Verified',len(result.namelist())-1,'changes across',len(keys),'base releases')
