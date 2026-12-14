import sys,glob,h
from concurrent.futures import ThreadPoolExecutor as T
from collections import Counter
fs=sorted(glob.glob('/home/audit67d/mut/s%s/*.idl'%sys.argv[1]))[:int(sys.argv[2])]; C=Counter()
def one(f): return h.rust('n',f),h.front('n',f)
with T(8) as ex:
    for f,(a,b) in zip(fs,ex.map(one,fs)):
        k=(a[0],b[0]); C[k]+=1
        if (a[0]=='REJ')!=(b[0]=='REJ') or 'CRASH' in b[0]: print(f,k,a[1][:1],b[1][:1] or b[2][-120:])
print(dict(C))
