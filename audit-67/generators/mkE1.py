s=open('E1.idl').read().split('\n')
o=[l for l in s if not l.startswith('  let cost')]
open('E1b.idl','w').write('\n'.join(o).replace('calls : Int, cost : Int','calls : Int').replace(', cost = cost',''))
o=[l for l in o if not l.startswith('  let calls')]
open('E1c.idl','w').write('\n'.join(o).replace('calls : Int, cost : Int','vars2 : Int').replace('calls = calls, cost = cost','vars2 = 0'))
