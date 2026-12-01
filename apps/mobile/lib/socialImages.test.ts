import assert from 'node:assert/strict';
import {test} from 'node:test';
import {cachedSocialImage,loadSocialImage} from './socialImages.ts';

test('a social image is read once per session and served from memory after',async()=>{
  const session={},other={};let reads=0;
  const read=async()=>{reads++;return {bytes:new Uint8Array([71,73,70]),mime:'image/gif'};};
  const [a,b]=await Promise.all([loadSocialImage(session,'card:m1',read),loadSocialImage(session,'card:m1',read)]);
  assert.equal(a,'data:image/gif;base64,R0lG');assert.equal(b,a);assert.equal(reads,1);
  assert.equal(cachedSocialImage(session,'card:m1'),a);
  assert.equal(await loadSocialImage(session,'card:m1',read),a);assert.equal(reads,1);
  assert.equal(cachedSocialImage(other,'card:m1'),null);
});

test('a failed read is not remembered',async()=>{
  const session={};let fail=true;
  const read=async()=>{if(fail)throw new Error('image_unavailable');return {bytes:new Uint8Array([1]),mime:'image/png'};};
  await assert.rejects(loadSocialImage(session,'sticker:s1',read),/image_unavailable/);
  assert.equal(cachedSocialImage(session,'sticker:s1'),null);
  fail=false;assert.equal(await loadSocialImage(session,'sticker:s1',read),'data:image/png;base64,AQ==');
});

test('the cache keeps the most recently used pictures only',async()=>{
  const session={},read=async()=>({bytes:new Uint8Array([1]),mime:'image/png'});
  for(let i=0;i<64;i++)await loadSocialImage(session,`card:${i}`,read);
  assert.notEqual(cachedSocialImage(session,'card:0'),null);
  await loadSocialImage(session,'card:64',read);
  assert.equal(cachedSocialImage(session,'card:1'),null);
  assert.notEqual(cachedSocialImage(session,'card:0'),null);
});
