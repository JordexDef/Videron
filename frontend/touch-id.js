// The native bridge authenticates the user and opens the encrypted data.
// Browser clients and desktop builds without Touch ID keep the password flow.
export function touchIDUnlock(bridge,{scope,spaceID='',target=''},unlock) {
  if (!bridge?.TouchIDStatus || !bridge.EnrollTouchID || !unlock) return
  const identity = [scope,spaceID,target]
  return {
    status:() => bridge.TouchIDStatus(...identity),
    enroll:password => bridge.EnrollTouchID(...identity,password),
    forget:bridge.ForgetTouchID ? () => bridge.ForgetTouchID(...identity) : undefined,
    unlock
  }
}
