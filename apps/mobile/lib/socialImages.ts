/** Vibez image card and shelf sticker pictures, read through the server and held in memory per session. */
import {avatarBase64} from './nativeAvatars.ts';

export type SocialImageRead=()=>Promise<{bytes:Uint8Array;mime:string}>;
type Cache={entries:Map<string,string>;pending:Map<string,Promise<string>>;chars:number};
const caches=new WeakMap<object,Cache>();
const MAX_ENTRIES=64,MAX_CHARS=24*1024*1024;

function cacheFor(owner:object):Cache {
  let cache=caches.get(owner);
  if(!cache){cache={entries:new Map(),pending:new Map(),chars:0};caches.set(owner,cache);}
  return cache;
}
export function cachedSocialImage(owner:object,key:string):string|null {
  const cache=caches.get(owner),uri=cache?.entries.get(key);
  if(!cache||uri===undefined)return null;
  cache.entries.delete(key);cache.entries.set(key,uri);return uri;
}
export function loadSocialImage(owner:object,key:string,read:SocialImageRead):Promise<string> {
  const cache=cacheFor(owner),known=cachedSocialImage(owner,key);
  if(known!==null)return Promise.resolve(known);
  const waiting=cache.pending.get(key);if(waiting)return waiting;
  const pending=(async()=>{
    try{
      const {bytes,mime}=await read(),uri=`data:${mime};base64,${avatarBase64(bytes)}`;
      if(uri.length>MAX_CHARS)return uri;
      const previous=cache.entries.get(key);if(previous!==undefined){cache.entries.delete(key);cache.chars-=previous.length;}
      cache.entries.set(key,uri);cache.chars+=uri.length;
      for(const [oldest,value] of cache.entries){
        if(cache.entries.size<=MAX_ENTRIES&&cache.chars<=MAX_CHARS)break;
        cache.entries.delete(oldest);cache.chars-=value.length;
      }
      return uri;
    }finally{cache.pending.delete(key);}
  })();
  cache.pending.set(key,pending);return pending;
}
