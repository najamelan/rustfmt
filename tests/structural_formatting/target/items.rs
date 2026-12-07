//@ rustfmt-config: structural_formatting.toml
//
// `use` (§9), attributes and comments (§6), where clauses and signatures (§7).
use
{
	crate        :: { BlockingHandle, JoinHandle, LocalSpawnHandle, SpawnHandle            } ,
	futures_task :: { FutureObj, LocalFutureObj, LocalSpawn, Spawn, SpawnError             } ,
	std          :: { convert::TryFrom, fmt, future::Future, rc::Rc                        } ,
	tokio        :: { runtime::{ Builder, Handle, Runtime, RuntimeFlavor }, task::LocalSet } ,
};



pub use
{
	actor_builder :: * ,
	actor_info    :: * ,

	// Addr::send requires SinkExt, so let's re-export that.
	//
	futures :: SinkExt ,
};



use
{
	// tracing_subscriber::fmt,
	//
	tracing_subscriber::prelude :: { *                                    } ,
	tracing_web                 :: { performance_layer, MakeConsoleWriter } ,
};

    mod peer_event    ;
pub mod request_error ;
    mod response      ;

pub use peer_err      :: { PeerErr, PeerErrCtx } ;
    use request_error :: RequestError            ;
pub use response      :: Response                ;


pub trait PeerExec<Wf: WireFormat = CborWF>:

	SpawnHandle< Result<Response<Wf>, PeerErr> > + SpawnHandle<()> + Clone + Send + Sync + 'static {}


impl<T, Wf: WireFormat> PeerExec<Wf> for T

	where T: SpawnHandle< Result<Response<Wf>, PeerErr> > + SpawnHandle<()> + Clone + Send + Sync + 'static

{}



mod import
{
	pub(crate) use
	{
		futures :: { future::FutureExt, lock::Mutex, ready, Sink, SinkExt, Stream    } ,
		std     :: { any::type_name, error::Error as ErrorTrait, fmt, future::Future } ,
		std     :: { ops::Deref, pin::Pin, sync::Arc, task::{ Context, Poll }        } ,

		futures::channel::mpsc::
		{
			self                                      ,
			Receiver          as FutReceiver          ,
			SendError         as FutSendError         ,
			Sender            as FutSender            ,
			UnboundedReceiver as FutUnboundedReceiver ,
			UnboundedSender   as FutUnboundedSender   ,
		},
	};
}



/// An executor that uses a [`tokio::runtime::Runtime`] with the current thread.
//
#[ derive( Debug, Clone ) ]
#[ cfg_attr( nightly, doc(cfg( feature = "tokio_ct" )) ) ]
//
pub struct TokioCt
{
	spawner: Spawner      ,
	local  : Rc<LocalSet> ,
}


#[ derive( Actor ) ]
//
struct MyActor
{
	count: u8,
}


impl Handler<Ping> for MyActor
{
	#[ async_fn ] fn handle( &mut self, _msg: Ping ) -> String
	{
		"pong".to_string()
	}
}


impl<A, M> Address<M> for Addr<A>

	where A: Handler<M> + 'static ,
	      M: Message              ,

{
	fn call( &mut self, msg: M ) -> Return<'_, ThesRes< <M as Message>::Return >> { Box::pin( async move
	{
		self.inner.call(msg).await
	})}
}


// The `:` is not aligned: `M` and `<T as Sink<M>>::Error` differ by 20 or more characters in length.
//
impl<M, T> Address<M> for Box<T>

	where M: Message                                                       ,
	      T: Address<M> + Identify + ?Sized                                ,
	      <T as Sink<M>>::Error: std::error::Error + Send + Sync + 'static ,

{}



impl<Event> SharedPharos<Event> where Event: 'static + Clone + Send
{
	/// Start Observing this Pharos object.
	//
	pub async fn observe_shared( &self, options: ObserveConfig<Event> )

		-> Result< Events<Event>, <Self as Observable<Event>>::Error >
	{
		self.pharos.lock().await.observe( options ).await
	}


	pub fn channel<E, TX, RX>( mut self, tx: TX, rx: RX ) -> Self

		where TX: Sink< BoxEnvelope<A>, Error = E > + Clone + Unpin + Send + 'static ,
		      E : Error + Sync + Send + 'static                                      ,
		      RX: Stream< Item = BoxEnvelope<A> > + Send + Unpin + 'static           ,

	{
		#[ allow( clippy::needless_borrow ) ]
		//
		increment_local( 4, &AsyncGlobal, tx );

		self
	}
}



impl Peer
{
	pub fn err_ctx
	(
		addr   : &WeakAddr<Self>                 ,
		sid    :  impl Into<Option< ServiceID >> ,
		cid    :  impl Into<Option< ConnID    >> ,
		context:  impl Into<Option< String    >> ,
	)
		-> PeerErrCtx
	{
		PeerErrCtx
		{
			peer_id  : addr.id()   .into() ,
			peer_name: addr.name() .into() ,
			context  : context     .into() ,
			sid      : sid         .into() ,
			cid      : cid         .into() ,
		}
	}
}



// A common chain of calls lines up whole, not only its last call.
//
fn parse_lock( pid: &str, start: &str ) -> Option<Lock>
{
	Some( Lock
	{
		pid  : pid   .parse().ok()? ,
		start: start .parse().ok()? ,
	})
}


struct Sum
{
	count:          u64 ,
	name : &'static str ,
}


fn prefixes
(
	first_parameter_with_a_long_name : &    str     ,
	second_parameter_with_a_long_name: &mut Vec<u8> ,
	third_parameter_with_a_long_name :      usize   ,
	fourth_parameter_name            : &'a  [u8]    ,
)
	-> u8 {}


fn literal_with_comment() -> Self
{
	Self
	{
		id          : addr_in.id() ,
		backpressure: bp           ,
		nursery                    ,

		// must not start at 0.
		//
		conn_id_counter: AtomicU64::new(1),
	}
}


async fn listen_request_results
(
	mut stream: NurseryStream< Result<Response<Wf>, PeerErr> > ,
	mut addr  : Addr< Peer<Wf> >                               ,
)
	-> Result< Response<Wf>, PeerErr > {}


// An array that is a value has its `[` on a line of its own, like the brace of a struct literal.
//
fn env( target: &Target, old_text: String, new: &Oid ) -> Vec<(&str, String)>
{
	let env =
	[
		( "GITOFISH_REPO", target.name.clone() ) ,
		( "GITOFISH_OLD" , old_text            ) ,
		( "GITOFISH_NEW" , new.to_string()     ) ,
	];

	vec!
	[
		( "GITOFISH_REPO", target.name.clone() ) ,
		( "GITOFISH_OLD" , old_text            ) ,
		( "GITOFISH_NEW" , new.to_string()     ) ,
	]
}


// A long `where` bound on an empty impl goes in a block.
//
impl<T> CustomSpawnHandle for T

	where T: SpawnHandle<String> + SpawnHandle<u8> + Send + Sync

{}


// Impls like the one next to them keep their `where` on the header line, up to 120 columns.
//
impl<R, T> SpawnBlocking<R> for &T where T: SpawnBlocking<R>, R: Send + 'static
{
	fn f() {}
}


impl<R, T: SpawnBlocking<R>> SpawnBlocking<R> for Box<T> where T: SpawnBlocking<R>, R: Send + 'static
{
	fn f() {}
}


impl<T> TokioIo for Instrumented<T> where T: TokioIo {}
impl<T> TokioIo for WithDispatch<T> where T: TokioIo {}

impl<T> YieldNow for Instrumented<T> where T: YieldNow {}
impl<T> YieldNow for WithDispatch<T> where T: YieldNow {}

// Consecutive one-line impls that are alike align their `for`, `where` and `{}`.
//
impl<T> Custom       for T where T: SpawnHandle<String> + SpawnHandle<u8>  + Send + Sync {}
impl<T> CustomLonger for T where T: SpawnHandle<String> + SpawnHandle<u16> + Send + Sync {}
