import math, struct, wave, sys
R=32000
def note(n): return 440.0*2**((n-69)/12)
def render(name, bpm, steps, bass, pad, bright):
    beat=60.0/bpm; step=beat/2; total=len(steps)*step; N=int(total*R)
    L=[0.0]*N; Rr=[0.0]*N
    def add(t0, dur, f, amp, pan, kind):
        n0=int(t0*R); n=int(dur*R)
        for i in range(n):
            t=i/R
            if kind=='pluck':
                env=math.exp(-t*5.0)*min(1.0,t*400)
                s=math.sin(2*math.pi*f*t)+0.35*math.sin(4*math.pi*f*t)*math.exp(-t*9)
            elif kind=='pad':
                env=min(1.0,t/0.4)*min(1.0,(dur-t)/0.4)
                s=math.sin(2*math.pi*f*t)+0.5*math.sin(2*math.pi*f*1.003*t)+0.2*math.sin(4*math.pi*f*t)
            else:
                env=math.exp(-t*2.5)*min(1.0,t*200)
                s=math.sin(2*math.pi*f*t)+0.25*math.sin(6*math.pi*f*t)*math.exp(-t*6)
            v=s*env*amp
            j=(n0+i)%N   # хвост заворачивается в начало: круг без шва
            L[j]+=v*(1-pan)*0.5*2; Rr[j]+=v*pan*0.5*2
    for k,n in enumerate(steps):
        if n is not None:
            add(k*step, step*3.0, note(n), 0.16 if bright else 0.13, 0.35+0.3*((k%4)/3), 'pluck')
    for k,(n,beats) in enumerate(bass):
        add(sum(b for _,b in bass[:k])*beat, beats*beat*1.1, note(n), 0.22, 0.5, 'bass')
    for k,(chord,beats) in enumerate(pad):
        t0=sum(b for _,b in pad[:k])*beat
        for i,n in enumerate(chord):
            add(t0, beats*beat, note(n), 0.05, 0.25+0.25*i, 'pad')
    peak=max(max(abs(x) for x in L), max(abs(x) for x in Rr))
    k=0.7/peak
    w=wave.open(name,'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(R)
    w.writeframes(b''.join(struct.pack('<hh', int(l*k*32767), int(r*k*32767)) for l,r in zip(L,Rr))); w.close()
    print(name, total)
# Двор: светлый перебор, до мажор — ля минор — фа — соль, 96 уд/мин, 16 долей = 10 с
yard=[60,64,67,72,67,64,60,64, 57,60,64,69,64,60,57,60, 53,57,60,65,60,57,53,57, 55,59,62,67,62,59,55,59]
render('yard.wav',96,yard,[(36,4),(33,4),(29,4),(31,4)],[((60,64,67),4),((57,60,64),4),((53,57,60),4),((55,59,62),4)],True)
# Погреб: медленно и низко, ре минор, 60 уд/мин, 12 долей = 12 с
cellar=[50,None,None,57,None,53,None,None, 48,None,None,55,None,52,None,None, 46,None,None,53,None,50,None,49]
render('cellar.wav',60,cellar,[(26,4),(24,4),(22,4)],[((50,53,57),4),((48,52,55),4),((46,50,53),4)],False)
