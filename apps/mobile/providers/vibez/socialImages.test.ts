import assert from 'node:assert/strict';
import {test} from 'node:test';
import {NativeTransport,cardImagePath,stickerImagePath} from './transport.ts';

test('image card and shelf routes name a message or shelf entry, never a URL',()=>{
  assert.equal(cardImagePath('m_1-a'),'/api/v1/messages/m_1-a/card-image');
  assert.equal(stickerImagePath('s1'),'/api/v1/stickers/s1/image');
  for(const bad of ['','a/b','https://example.org/a.gif','a b','x'.repeat(129)]){
    assert.equal(cardImagePath(bad),null);assert.equal(stickerImagePath(bad),null);
  }
});

test('card and sticker images are read from the server with the session bearer and checked',async()=>{
  let body:Uint8Array<ArrayBuffer>=new TextEncoder().encode('GIF89a'),mime='image/gif',length:string|null='6',swap=false;
  const calls:{url:string;options:RequestInit}[]=[];
  const transport=new NativeTransport('https://native.example',async(input,options)=>{
    calls.push({url:String(input),options:options!});if(swap)transport.restore('replacement');
    const headers:Record<string,string>={'content-type':mime};if(length!==null)headers['content-length']=length;
    return new Response(body,{headers});
  });transport.restore('private-token');
  assert.deepEqual(await transport.cardImage('m1'),{bytes:body,mime:'image/gif'});
  assert.equal(calls[0].url,'https://native.example/api/v1/messages/m1/card-image');
  assert.equal(new Headers(calls[0].options.headers).get('authorization'),'Bearer private-token');
  assert.equal(calls[0].options.redirect,'error');
  mime='image/webp; charset=binary';
  assert.equal((await transport.stickerImage('s1')).mime,'image/webp');
  assert.equal(calls[1].url,'https://native.example/api/v1/stickers/s1/image');
  mime='image/svg+xml';await assert.rejects(transport.stickerImage('s1'),/invalid_image/);
  mime='text/html';await assert.rejects(transport.cardImage('m1'),/invalid_image/);
  mime='image/png';length=String(2*1024*1024+1);await assert.rejects(transport.cardImage('m1'),/invalid_image/);
  length=null;body=new Uint8Array(2*1024*1024+1);await assert.rejects(transport.cardImage('m1'),/invalid_image/);
  body=new Uint8Array(0);await assert.rejects(transport.cardImage('m1'),/invalid_image/);
  body=new Uint8Array([1]);swap=true;await assert.rejects(transport.cardImage('m1'),/invalid_image/);
  const sent=calls.length;
  await assert.rejects(transport.cardImage('../escape'),/invalid_image/);
  await assert.rejects(transport.stickerImage('https://example.org/a.gif'),/invalid_image/);
  assert.equal(calls.length,sent);
});
