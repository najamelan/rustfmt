//@ rustfmt-config: structural_formatting.toml
//
// Blank lines: STYLE.md §4.
//
// 3 between a body of 12 lines or more and another item with a body, 2 between other items, 2
// around block statements and nested items, at most 1 at the edge of a body, 0 or 1 inside statement
// sequences as written by the author.


use crate::{ import::*, Channel, ErrorKind, Events, Observable, Observe, ObserveConfig, PharErr };


pub struct Pharos<Event> where Event: 'static + Clone + Send
{
	observers : Vec<Option< Sender<Event> >> ,
	free_slots: Vec<usize>                   ,
	closed    : bool                         ,
}


impl<A> PartialEq for Addr<A>
{
	fn eq( &self, other: &Self ) -> bool
	{
		self.inner == other.inner
	}
}


impl<A> Eq for Addr<A> {}


impl<Event> Pharos<Event> where Event: 'static + Clone + Send
{
	/// Returns the number of actual observers that are still listening.
	//
	pub fn num_observers( &mut self ) -> usize
	{
		let mut count = 0;


		for (i, opt) in self.observers.iter_mut().enumerate()
		{
			if let Some( observer ) = opt
			{
				if !observer.is_closed() { count += 1; }

				else
				{
					self.free_slots.push(i);
					*opt = None
				}
			}
		}


		count
	}



	fn observe( &mut self, options: ObserveConfig<Event> ) -> Observe<'_, Event, Self::Error> { async move
	{
		if self.closed
		{
			return Err( ErrorKind::Closed.into() );
		}


		let (events, sender) = Events::new( options );
		let slot             = self.free_slots.pop();


		// Try to reuse a free slot
		//
		if let Some(i) = slot
		{
			self.observers[i] = Some( sender );
		}

		else
		{
			self.observers.push( Some(sender) );
		}


		Ok( events )

	}.boxed() }



	async fn route( &self, k: &str, v: &mut Box<dyn Any> ) -> Result<(), ThesErr>
	{
		match k
		{
			"Actor1" =>
			{
				let addr: &mut Addr<Actor1> = v.downcast_mut().unwrap();

				addr.send( Ping ).await?;
			}

			"Actor2" =>
			{
				let addr: &mut Addr<Actor2> = v.downcast_mut().unwrap();

				addr.send( Ping ).await?;
			}

			"Quiet" => {}
			_       => unreachable!()
		}


		fn helper( x: usize ) -> usize
		{
			x + 1
		}


		Ok(())
	}
}



// In a trait: 2 around functions with a body under 12 lines, 2 between a long body and a function
// without a body.
//
pub trait Actor
{
	/// Gets called before the mailbox starts.
	//
	fn started( &mut self ) -> Return<'_, ()> { Box::pin( async {} ) }


	/// Handle a message.
	//
	fn handle( &mut self, msg: Add ) -> Return<'_, ()>;


	fn stopped( &mut self ) -> Return<'_, ()>
	{
		let a = 1;
		let b = 2;
		let c = 3;

		let d = 4;
		let e = 5;
		let f = 6;

		let g = 7;
		let h = 8;

		Box::pin( async move
		{
			drop( (a, b, c, d, e, f, g, h) )
		})
	}
}


// Items whose code is one line, with doc comments or an attribute on their own lines: 2.
//
#[ cfg( feature = "derive" ) ]
//
pub use thespis_derive::{ async_fn, Actor };


use std::{ future::Future, pin::Pin };


/// A boxed future that is `Send`.
//
pub type Return<'a, R> = Pin<Box< dyn Future<Output = R> + 'a + Send >>;


/// A boxed future that is not `Send`.
//
pub type ReturnNoSend<'a, R> = Pin<Box< dyn Future<Output = R> + 'a >>;


// A statement with a delimiter on a line of its own: 1 blank line around it.
//
fn poll_ready( &mut self, cx: &mut Context<'_> ) -> Poll< Result<(), ThesErr> >
{
	match self.tx.poll_ready(cx)
	{
		Ok(_) => Poll::Ready( Ok(()) ),

		Err(e) =>
		{
			let err = ThesErr::MailboxClosed
			{
				info: self.info.clone() ,
				src : e.into()          ,
			};

			Poll::Ready( Err(err) )
		}
	}
}



// A block that is the last statement of its block gets one blank line before it, not 2: nothing
// follows it to set it apart from.
//
fn last_block()
{
	let peer_id = 5;

	let unordered = subscribers.iter().map( |sub|
	{
		let msg = msg.clone();

		async move
		{
			debug!( "PubSub: Send to subscriber" );

			if let Err(e) = sub.send(msg).await
			{
				error!
				(
					"PubSub (Peer id: {:?}): subscriber (id: {}, name: {:?}) fails to receive message: {}",
					peer_id    ,
					sub.id()   ,
					sub.name() ,
					e          ,
				);
			}
		}
	});
}
