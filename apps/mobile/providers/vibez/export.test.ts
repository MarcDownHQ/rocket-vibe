import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import {createWriteQueue} from '../../db/writeQueue.ts';
import {NativeStore} from './store.ts';
import type {NativeTransport} from './transport.ts';
import {nativeTestDatabase} from './testDatabase.ts';
import {createVibezProvider} from './index.ts';
import type {Message} from './protocol.generated.ts';
const fixture=JSON.parse(readFileSync(new URL('../../../../docs/protocol/v1.fixture.json',import.meta.url),'utf8'));

test('the export pages the room back by position, each root with its thread replies, deleted messages kept',async()=>{
  const session={baseUrl:'http://localhost:3400',authToken:'token',userId:fixture.session.user.id,username:'alice',kind:'vibez' as const,siteUrl:null,nativeInstanceId:fixture.discovery.instance_id,nativeDataEpoch:fixture.discovery.data_epoch};
  const {db,adapter}=nativeTestDatabase(),store=new NativeStore(adapter,createWriteQueue(),session);
  const room=fixture.room.id as string;
  await store.applySnapshot({protocol_version:1,rooms:[{...fixture.room,read_state:{...fixture.parity.read_state,membership_version:'grant',room_id:room}}],messages:[],cursor:'initial'});
  const message=(id:string,position:string,over:Partial<Message>={}):Message=>({...fixture.message,id,position,room_id:room,thread:null,reply_to:null,system:null,files:[],...over});
  const history:{before?:string}[]=[],threads:{root:string;before?:string}[]=[];
  const transport={discover:async()=>({...fixture.discovery,capabilities:{...fixture.discovery.capabilities,threads:true}}),me:async()=>fixture.session.user,
    changes:async()=>({protocol_version:1,changes:[],cursor:'initial',has_more:false}),socketUrl:async()=> 'ws://localhost/fake',
    history:async(_room:string,before?:string)=>{
      history.push({before});
      return before===undefined
        ?{messages:[message('m3','30',{thread:{replies:'2',last_reply_at:fixture.message.created_at}}),message('m2','20',{deleted:true,text:''})],has_more:true}
        :{messages:[message('m1','10')],has_more:false};
    },
    thread:async(root:string,before?:string)=>{
      threads.push({root,before});
      return before===undefined
        ?{root:message(root,'30'),messages:[message('t2','32',{reply_to:root})],has_more:true,read_state:{}}
        :{root:message(root,'30'),messages:[message('t1','31',{reply_to:root})],has_more:false,read_state:{}};
    },
  } as unknown as NativeTransport;
  const socket=()=>{
    const value={readyState:1,onopen:null,onclose:null,onerror:null,onmessage:null,close:()=>{}} as unknown as WebSocket;
    queueMicrotask(()=>value.onopen?.(new Event('open')));return value;
  };
  const provider=createVibezProvider(session,{kind:'vibez'} as never,()=>'id',store,{transport,socket});
  try {
    await provider.native!.chat.connect();
    const first=await provider.actions.historyBefore!(room,'c',null);
    assert.deepEqual(first.messages.map(m=>[m.id,m.threadId,m.deleted]),[['m3',null,false],['m2',null,true],['t2','m3',false],['t1','m3',false]]);
    assert.equal(first.next,'20');
    const second=await provider.actions.historyBefore!(room,'c',first.next);
    assert.deepEqual(second.messages.map(m=>m.id),['m1']);
    assert.equal(second.next,null);
    assert.deepEqual(history,[{before:undefined},{before:'20'}]);
    assert.deepEqual(threads,[{root:'m3',before:undefined},{root:'m3',before:'32'}]);
  } finally {provider.native!.chat.stop();await new Promise(resolve=>setImmediate(resolve));db.close();}
});
