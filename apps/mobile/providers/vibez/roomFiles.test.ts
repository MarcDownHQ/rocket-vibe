import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import {createWriteQueue} from '../../db/writeQueue.ts';
import {NativeChat} from './chat.ts';
import {NativeStore} from './store.ts';
import {NativeTransport} from './transport.ts';
import {nativeTestDatabase} from './testDatabase.ts';
import {vibezFilePage} from './roomFiles.ts';
import {createVibezProvider} from './index.ts';
import type {Message} from './protocol.generated.ts';
const fixture=JSON.parse(readFileSync(new URL('../../../../docs/protocol/v1.fixture.json',import.meta.url),'utf8'));

const file=(id:string,media_type:string,filename:string)=>({id,room_id:'room-id',bytes:'2048',sha256:'b'.repeat(64),media_type,filename,encrypted:false});
const message=(id:string,position:string,files:ReturnType<typeof file>[]):Message=>({...fixture.message,id,position,files});

test('each message file becomes a room file, its next page before the last position',()=>{
  const page=vibezFilePage([message('m2','20',[file('f2','image/png','shot.png')]),message('m1','10',[file('f1','application/pdf','spec.pdf')])],true);
  assert.deepEqual(page.files[0],{
    id:'f2',messageId:'m2',name:'shot.png',mime:'image/png',kind:'image',size:2048,ts:Date.parse(fixture.message.created_at),author:'Alice',
    source:{path:'/api/v1/files/f2',thumbnail:null,encryption:null},
  });
  assert.equal(page.files[1]?.kind,'file');
  assert.equal(page.next,'10');
  assert.equal(vibezFilePage([message('m1','10',[file('f1','video/mp4','clip.mp4')])],false).next,null);
  assert.equal(vibezFilePage([],true).next,null);
});

test('the transport asks the files route, before a position when paging',async()=>{
  const called:string[]=[];
  const transport=new NativeTransport('http://localhost:3400',async(input)=>{
    called.push(String(input));return new Response(JSON.stringify(fixture.search_page),{status:200});
  });
  transport.restore('files-test-token');
  await transport.roomFiles('room');await transport.roomFiles('room','9007199254740993');
  assert.deepEqual(called.map(u=>{const url=new URL(u);return url.pathname+url.search;}),['/api/v1/rooms/room/files','/api/v1/rooms/room/files?before=9007199254740993']);
});

test('the list is offered only on a server announcing room_files, and a page is checked before use',async()=>{
  const session={baseUrl:'http://localhost:3400',authToken:'token',userId:fixture.session.user.id,username:'alice',kind:'vibez' as const,siteUrl:null,nativeInstanceId:fixture.discovery.instance_id,nativeDataEpoch:fixture.discovery.data_epoch};
  const {db,adapter}=nativeTestDatabase(),store=new NativeStore(adapter,createWriteQueue(),session);
  const room={...fixture.room,read_state:{...fixture.parity.read_state,membership_version:'grant',room_id:fixture.room.id}};
  await store.applySnapshot({protocol_version:1,rooms:[room],messages:[],cursor:'initial'});
  const carrying=(id:string,position:string)=>({...message(id,position,[{...file(`f-${id}`,'image/png',`${id}.png`),room_id:room.id}]),room_id:room.id});
  let page={membership_version:'grant',messages:[carrying('m2','20'),carrying('m1','10')],has_more:true};
  let announced=true;
  const transport={discover:async()=>({...fixture.discovery,capabilities:{...fixture.discovery.capabilities,room_files:announced}}),me:async()=>fixture.session.user,
    changes:async()=>({protocol_version:1,changes:[],cursor:'initial',has_more:false}),socketUrl:async()=> 'ws://localhost/fake',
    roomFiles:async()=>page,
  } as unknown as NativeTransport;
  const socket=()=>{
    const value={readyState:1,onopen:null,onclose:null,onerror:null,onmessage:null,close:()=>{}} as unknown as WebSocket;
    queueMicrotask(()=>value.onopen?.(new Event('open')));return value;
  };
  const chat=new NativeChat(session,store,()=>{throw new Error('Read-only files');},{transport,socket});
  try {
    await chat.connect();
    const first=await chat.roomFiles(room.id);
    assert.deepEqual(first.messages.map(m=>m.id),['m2','m1']);assert.equal(first.more,true);
    assert.equal((await store.messages(room.id,100)).length,0);
    page={...page,messages:[{...carrying('m3','30'),files:[]}]};await assert.rejects(chat.roomFiles(room.id),/invalid_files_page/);
    page={...page,messages:[carrying('m1','10'),carrying('m2','20')]};await assert.rejects(chat.roomFiles(room.id),/invalid_files_page/);
    page={...page,messages:[carrying('m2','20')]};await assert.rejects(chat.roomFiles(room.id,'20'),/invalid_files_page/);
    page={...page,membership_version:'old'};await assert.rejects(chat.roomFiles(room.id),/delivery_revalidate/);
  } finally {chat.stop();await new Promise(resolve=>setImmediate(resolve));}
  announced=false;
  const provider=createVibezProvider(session,{kind:'vibez'} as never,()=>'id',store,{transport,socket});
  try {
    await provider.native!.chat.connect();
    assert.equal(provider.actions.roomFiles,undefined);
  } finally {provider.native!.chat.stop();await new Promise(resolve=>setImmediate(resolve));db.close();}
});
