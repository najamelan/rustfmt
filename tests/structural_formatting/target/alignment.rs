//@ rustfmt-config: structural_formatting.toml
//
// Horizontal alignment: STYLE.md §5. Only consecutive lines are aligned: a blank line ends the group.
// Crate attributes on one line have their closing `]` aligned, with the `)` of their arguments; a
// block comment counts as one token.
#![ doc = include_str!( "../README.md" )                     ]
#![ doc   ( html_root_url = "https://docs.rs/thespis_impl" ) ]
#![ deny  ( /*missing_docs,*/ bare_trait_objects           ) ]
#![ forbid( unsafe_code                                    ) ]

mod actor_builder ;
mod actor_info    ;
mod addr          ;
mod addr_inner    ;
mod weak_addr     ;



impl<A> fmt::Debug for Addr<A>
{
	fn fmt( &self, f: &mut fmt::Formatter<'_> ) -> fmt::Result
	{
		let name = match self.name().is_empty()
		{
			true  => String::new()                  ,
			false => format!( ", {}", self.name() ) ,
		};

		write!
		(
			f                          ,
			"Addr<{}> ~ {}{}"          ,
			std::any::type_name::<A>() ,
			&self.id()                 ,
			name                       ,
		)
	}
}



impl<A> fmt::Display for Addr<A>
{
	fn fmt( &self, f: &mut fmt::Formatter<'_> ) -> fmt::Result
	{
		match self.name().is_empty()
		{
			true  => write!( f, "{} ({})"    , self.inner.type_name(), self.id()              ) ,
			false => write!( f, "{} ({}, {})", self.inner.type_name(), self.id(), self.name() ) ,
		}
	}
}


impl<S> WsStream<S> where S: AsyncRead + AsyncWrite + Send + Unpin
{
	pub fn new( inner: ATungSocket<S> ) -> Self
	{
		let c           = inner.get_config();
		let buffer_size = std::cmp::min( c.max_write_buffer_size, c.max_message_size.unwrap_or(usize::MAX) );

		Self
		{
			buffer_size                                             ,
			inner      : IoStream::new( TungWebSocket::new(inner) ) ,
		}
	}
}



fn response_examples( req: Request<Body> ) -> ResponseFuture
{
	match ( req.method(), req.uri().path() )
	{
		( &Method::GET, "/"              )  |
		(  Method::GET, "/index.html"    )  |
		( &Method::GET, "/big_file.html" ) => simple_file_send( INDEX ),

		( &Method::GET, "/no_file.html"  ) =>
		{
			// Test what happens when file cannot be be found
			//
			simple_file_send( "this_file_should_not_exist.html" )
		}

		_ =>
		{
			Box::new( future::ok
			(
				Response::builder()
					.status( StatusCode::NOT_FOUND )
					.body  ( Body::empty()         )
					.unwrap()
			))
		}
	}
}



// Arms on several lines get a blank line around them, and the `=>` of a vertical or-pattern
// stays under its `|`, whatever the arms next to it.
//
fn parse_flag( value: &str ) -> Result<bool>
{
	match value
	{
		""       |
		"0"      |
		"false"  |
		"no"    => Ok( false ),

		"1"     |
		"true"  |
		"yes"  => Ok( true ),

		other => bail!( "expected true or false, got '{other}'" )
	}
}



fn send_all( addr: &mut Addr<Sum> )
{
	col.insert( "Address<Ping>", Box::new(addr1.clone_box()) );
	col.insert( "Actor1"       , Box::new(addr1            ) );
	col.insert( "Actor2"       , Box::new(addr2            ) );

	assert_eq!( addr.call(Add(10)).await, Ok(10) );
}


// Lines aligned on `=` that start alike space their generic brackets alike: `Box< dyn `.
//
type K<R>  = Box< dyn FnOnce() -> R + Send >;
type L     = Box< dyn FnMut(&Event) -> bool + Send >;
type M     = Box< dyn Fn() >;
type N     = Box< dyn Fn() + Send >;
type O     = Vec< Box<dyn FnMut()> >;
type P<Wf> = Box< dyn Fn(&ServiceID) -> Box< dyn Relay<Wf> > + Send >;


// Up to 25 spaces in one place. When a run must split, the outlier stands alone.
//
fn info( &self ) -> &Arc<ActorInfo>
{
	match self
	{
		Self::ActorStoppedBeforeResponse { info, .. } => info ,
		Self::MailboxClosed              { info, .. } => info ,
		Self::Spawn                      { info, .. } => info ,
	}
}


async fn relay( exec: impl Spawn )
{
	let (mut provider_addr, _provider_evts) = peer_connect( connect, exec.clone(), "relay_to_provider" ).await;
	let provider_addr2 = provider_addr.clone();
	let ex1            = exec.clone();
}


// A `&&` or `||` chain of 60 characters or more: one operand per line, operands and comparisons
// aligned.
//
fn eq( &self, other: &Self ) -> bool
{
	   std::mem::discriminant( self ) == std::mem::discriminant( other )
	&& self.actor_info()              == other.actor_info()
}


fn key( evt: &KeyboardEvent )
{
	if    evt.code()      != "Enter"
	   || evt.shift_key()
	   || retries.count() >  MAX_RETRIES_FOR_THIS
	{
		x();
	}


	if self.rx.is_none() || self.tx.is_none() { x(); }
}



// A leading `!` has a column of its own. A condition in parentheses has its `(` and `)` on lines of
// their own, with a blank line before a `)` that has a call on it.
//
fn digits( value: &str ) -> Option<String>
{
	if    !self.closed
	   &&  self.observers.iter().all( |o| o.is_none() )
	   &&  self.free_slots.is_empty()
	{
		return None;
	}


	(
		   !value.is_empty()
		&&  value.bytes().all( |b| b.is_ascii_digit() )

	).then( || value.to_string() )
}



// A binary operator has a column of its own, so what follows it lines up, and a body that only
// ends with a block still has its comma aligned.
//
fn mode( exec: bool, mode: Option<u32> ) -> u32
{
	match ( self.ids.is_some(), mode )
	{
		( _    , Some(m) ) => m & 0o775                                   ,
		( false, None    ) => DEFAULT_FILE | if exec { 0o110 } else { 0 } ,
		( true , None    ) => ROOT_FILE    | if exec { 0o100 } else { 0 } ,
	}
}


async fn send_to_handler()
{
	match a.send(msg).await
	{
		Ok (_) => Ok ( Response::Nothing            ) ,
		Err(_) => Err( PeerErr::HandlerDead { ctx } ) ,
	}
}


fn spaced_pattern()
{
	match result
	{
		Ok ( handle ) => Ok ( handle.await ) ,
		Err( err    ) => Err( err          ) ,
	}
}


fn nested_variants()
{
	match evt
	{
		Poll::Ready(p) => match p
		{
			Ok(_)  => Poll::Ready( Ok(()) ) ,
			Err(e) => Poll::Ready( Err(e) ) ,
		}

		Poll::Pending => Poll::Pending
	}
}



// A chain with some aligned calls has all its `(` in one column, and its `)` too, but for a long
// outlier that would move the others by more than 3 spaces.
//
fn spawn_action( command: &mut Command )
{
	command

		.args         ( args              )
		.current_dir  ( dir               )
		.env_clear    ()
		.env          ( "PATH", PATH      )
		.env          ( "LANG", "C.UTF-8" )
		.envs         ( env.iter().map(|(k, v)| (k, v)) )
		.stdin        ( input             )
		.stdout       ( out.try_clone()?  )
		.stderr       ( out               )
		.process_group(0);
}



// A long condition does not go on one line with its block.
//
fn sync_commits()
{
	for oid in walk
	{
		let oid = oid?;

		if repo.find_commit(oid)?.message().is_ok_and( |m| m.starts_with( sync::MESSAGE ) )
		{
			found.push(oid);
		}
	}
}


// A group of `let` statements with some aligned `;` has all of them aligned, its tuples have
// their `,` and `)` aligned, and a blank line follows it. A leading `!` has a column of its own
// in the arguments.
//
fn failed_notification_retried()
{
	let f              = Fixture::new()        ;
	let (failing, _  ) = notifier( &f, true  ) ;
	let (notify , out) = notifier( &f, false ) ;

	first_push( &f, &[("index.html", "v1")] );

	assert!(  text.contains(&format!("commits={security}\n")), "{text}" );
	assert!(  text.contains( "  M index.html\n"             ), "{text}" );
	assert!( !text.contains(&c2.to_string()                 ), "{text}" );
}



// Aligned `=>` are worth much: a short pattern is padded to the longest arm, however short it is,
// within the limit of 24 spaces.
//
fn arm_cost()
{
	match before.get( name )
	{
		None                        => installed.push( format!("{name} {version}"        ) ) ,
		Some(old) if old != version => upgraded .push( format!("{name} {old} → {version}") ) ,
		Some(_)                     => {}
	}


	match res
	{
		Poll::Ready( Err(e) ) => assert_eq!( ErrorKind::Closed, e.kind() ) ,
		_                     => unreachable!( "wrong result " )           ,
	}
}



// Calls of the same method on different receivers line up their `.`. A call nested last in an
// aligned call is tight, so the nesting shows. Lines that all call the same function with as many
// arguments are worth more spaces before their end.
//
fn same_method()
{
	n.set_inner_text( &format!("{}: ", nick)                                                                     );
	m.set_inner_text(  line                                                                                      );
	t.set_inner_text( &format!("{:02}:{:02}:{:02} - ", time.get_hours(), time.get_minutes(), time.get_seconds()) );

	index.add_path( std::path::Path::new("hostname"                ) ).expect( "add" );
	index.add_path( std::path::Path::new("ssh/ssh_host_ed25519_key") ).expect( "add" );
}


// A group of `let` that all end in the same column has tight `;`, like the call statements after it.
//
fn default_branch()
{
	let plain = load( ""               ).expect( "load" );
	let live  = load( "branch: live\n" ).expect( "load" );

	assert_eq!( plain.branch, "deploy" );
}


// The same field, method or `.await` on different receivers as the last argument: the spaces go
// before the `.`, and the closing parentheses line up.
//
fn receivers()
{
	println!( "A string from process_request: {}", request_handle.await );
	println!( "A u8 from other_request: {}"      , other_handle  .await );

	drop( sum_handle  .await );
	drop( sumin_handle.await );
}



// Calls with the same structure, where only the function name differs, align like the same call:
// closures that are the whole value of a `let` included. The same function on different types pads
// before the `::`. Different paths with different arguments do not align.
//
fn same_structure() -> Result<(), DynError>
{
	foo();

	let on_submit = move |e| connect_submit( e, addr1.clone() );
	let on_reset  = move |e| connect_reset ( e, addr2.clone() );

	AsyncGlobal::block_on( lib_function("async-global-executor", AsyncGlobal) )?;
	AsyncStd   ::block_on( lib_function("async-std"            , AsyncStd   ) )?;

	Ok( Self
	{
		spawner: Spawner::Runtime( Rc::new(rt) ) ,
		local  : Rc::new( LocalSet::new() )      ,
	})
}



// A trailing comment after an arm is not part of it: the commas are aligned without it, and the
// comment stays after the comma, also on the last arm.
//
fn arm_comments( res: Result<u8, String> ) -> u8
{
	let a = match res
	{
		Ok(v)  => v                         ,
		Err(e) => unreachable!( "{:?}", e ) , // only happens if we closed it.
	};

	match a
	{
		0 => "a // not a comment" , // zero.
		1 => three()              ,
		_ => four()               , // other
	}
}
