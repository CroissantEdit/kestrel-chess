"""Independent scalar .knn inference and complete smoke .kbin validation."""
from array import array
import json
from pathlib import Path
import random
import struct
import sys
import tempfile
import chess
from verify_uci import UCI, ROOT

HL=256

def trunc_div(n,d):
    return abs(n)//d * (-1 if n<0 else 1)

def check_net(buckets,outputs):
    rng=random.Random(1234)
    layout=bytes((k//16)%buckets for k in range(64))
    ft=array('h',(rng.randrange(-8,9) for _ in range(buckets*768*HL)))
    bias=array('h',(rng.randrange(-80,81) for _ in range(HL)))
    out=array('h',(rng.randrange(-127,128) for _ in range(outputs*2*HL)))
    out_bias=[rng.randrange(-16320,16321) for _ in range(outputs)]
    def le(a):
        a=array(a.typecode,a)
        if sys.byteorder!='little': a.byteswap()
        return a.tobytes()
    data=b'KSTRLNN1'+struct.pack('<6I',buckets,HL,outputs,255,64,400)+layout
    data+=le(ft)+le(bias)+le(out)+struct.pack('<'+'i'*outputs,*out_bias)
    def scalar(b):
        accum=[]
        for p in [chess.WHITE,chess.BLACK]:
            flip=0 if p else 56
            k=b.king(p)^flip
            mirror=7 if k%8>=4 else 0
            bucket=layout[k^mirror]
            a=list(bias)
            for s,piece in b.piece_map().items():
                side=int(piece.color!=p)
                f=bucket*768+side*384+(piece.piece_type-1)*64+(s^flip^mirror)
                row=f*HL
                for i in range(HL): a[i]+=ft[row+i]
            accum.append(a)
        stm=0 if b.turn else 1
        div=(32+outputs-1)//outputs
        ob=min(outputs-1,(len(b.piece_map())-2)//div)
        total=0
        for half in range(2):
            for i,v in enumerate(accum[stm^half]):
                v=max(0,min(255,v))
                total+=v*v*out[ob*2*HL+half*HL+i]
        raw=trunc_div((trunc_div(total,255)+out_bias[ob])*400,255*64)
        raw=max(-30753,min(30753,raw))
        return raw,trunc_div(raw*(200-min(200,b.halfmove_clock)),200)
    u=UCI()
    count=0
    try:
        with tempfile.TemporaryDirectory(prefix='kestrel-format-') as tmp:
            path=Path(tmp)/'random.knn'
            path.write_bytes(data)
            u.send(f'setoption name EvalFile value {path}')
            u.send('isready');_,seen=u.until('readyok')
            assert any('loaded network' in s for s in seen),seen
            b=chess.Board()
            for i in range(120):
                if b.is_game_over(): b=chess.Board()
                u.position(b);u.send('eval')
                line,_=u.until('info string eval')
                parts=line.split()
                raw,scaled=scalar(b)
                assert int(parts[3])==scaled and int(parts[6])==raw,(b.fen(),line,raw,scaled)
                assert parts[-1]=='NNUE'
                count+=1
                b.push(rng.choice(list(b.legal_moves)))
            # Exercise search using the runtime net and its lazy accumulator path.
            t,lines=u.search(chess.Board(),'go depth 7')
            assert any('info depth 7 ' in s for s in lines)
    finally:
        u.close()
    return count

def check_records():
    count=0
    outcomes=[0,0,0]
    for path in sorted((ROOT.parent/'data').glob('smoke.kbin_t*')):
        data=path.read_bytes()
        assert len(data)%32==0,path
        for offset in range(0,len(data),32):
            record=data[offset:offset+32]
            occ=struct.unpack_from('<Q',record)[0]
            score,result,stm,halfmove,reserved,fullmove=struct.unpack_from('<hBBBBH',record,24)
            assert occ.bit_count()<=32 and result<=2 and stm<=1 and reserved==0
            b=chess.Board(None)
            squares=list(chess.scan_forward(occ))
            for i,sq in enumerate(squares):
                nibble=(record[8+i//2]>>((i%2)*4))&15
                assert nibble%8<=5
                b.set_piece_at(sq,chess.Piece(nibble%8+1,nibble<8))
            b.turn=stm==0;b.halfmove_clock=halfmove;b.fullmove_number=fullmove
            assert b.is_valid(),(path,offset,b.fen(),b.status())
            assert not b.is_check(),(path,offset)
            assert int(b.occupied)==occ
            assert len(b.pieces(chess.KING,chess.WHITE))==1
            assert len(b.pieces(chess.KING,chess.BLACK))==1
            assert -30754<score<30754
            outcomes[result]+=1
            count+=1
    assert count>1000,count
    return {'records':count,'outcomes_black_draw_white':outcomes}

if __name__=='__main__':
    result={'scalar_nnue_positions':check_net(1,1)+check_net(4,3),'kbin':check_records()}
    (ROOT/'tests/format-results.json').write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps(result,indent=2))
