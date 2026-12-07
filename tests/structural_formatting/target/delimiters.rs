//@ rustfmt-config: structural_formatting.toml
//
// Spacing inside delimiters: STYLE.md §3.


use crate::{ import::*, ActorBuilder, Addr, StrongCount, WeakAddr };


#[ derive( Debug, Clone, Copy, PartialEq, Eq ) ]
//
pub struct Add( usize );


#[ derive( Debug, Clone ) ]
//
enum Spawner
{
	Runtime( Rc<Runtime> ) ,
	Handle ( Handle      ) ,
}


pub(crate) struct Mailbox<A: 'static>
{
	rx    : Receiver< BoxEnvelope<A>     > ,
	info  : Arc     < ActorInfo          > ,
	strong: Arc     < Mutex<StrongCount> > ,
}



impl<A: 'static> Mailbox<A>
{
	pub(crate) fn new( rx: Receiver< BoxEnvelope<A> >, info: Arc<ActorInfo> ) -> Self
	{
		let strong = Arc::new( Mutex::new(StrongCount::new()) );

		Self { rx, info, strong }
	}


	pub fn observers( &self ) -> Vec<Option< Sender<Event> >>
	{
		Vec::with_capacity(10)
	}


	pub fn poll_flush( self: Pin<&mut Self>, cx: &mut Context<'_> ) -> Poll< io::Result<()> >
	{
		Poll::Ready( Ok(()) )
	}


	pub fn registry( &self ) -> Arc<Mutex< HashMap<String, Vec<u8>> >>
	{
		Arc::new( Mutex::new(HashMap::new()) )
	}
}



fn spawn_sum( exec: &impl Spawn ) -> Result< Addr<Sum>, SpawnError >
{
	// A nested call with a single simple argument is tight.
	//
	let rt      = Spawner::Runtime( Rc::new(rt) );
	let filter  = Some( Filter::Pointer(filter) );
	let (a, mb) = Addr::builder( "sum" ).bounded( Some(BOUNDED) ).build();


	for (i, opt) in observers.iter_mut().enumerate()
	{
		if let Some( observer ) = opt { observer.close(); }
	}


	let result = addr.call( Add(10) ).await;


	match result
	{
		Ok(sum) => trace!( "sum: {}", sum ) ,
		Err(e)  => error!( "error: {}", e ) ,
	}


	let rt = builder.build().map_err( |e| TokioCtErr::Builder( e.kind() ) )?;

	mb.start( Sum(5), exec )
}


pub(crate) mod color;


// An item of an array on several lines has a blank line before and after it.
//
pub const BUILT_IN: &[BuiltIn] =
&[
	BuiltIn
	{
		name : "systemd",
		when : &["systemd/**", "fstab", "crypttab"],
		check: None,
		run  : Some( &["systemctl", "daemon-reload"] ),
		unit : None,
	},

	BuiltIn
	{
		name : "sysctl",
		when : &["sysctl.conf", "sysctl.d/**"],
		check: None,
		run  : Some( &["sysctl", "--system"] ),
		unit : None,
	},
];



// When fields have attributes, each field on several lines has a blank line before and after it.
//
struct Declared
{
	#[ serde( default ) ]
	when: Option< Vec<String> >,

	#[ serde( default ) ]
	check: Option<CommandLine>,
}
